//! Trạng thái khung: module nào đang hiện, ai được focus, và hàng đợi yêu cầu.
//! Quyết định hiện ẩn đọc từ registry (ổ, chuẩn, relation). Không có egui ở đây.

use crate::i18n::{label, t};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use std::time::{Duration, Instant};

use eframe::egui;
use yisus_core_entity::{EntityId, LayoutEntry, Registry, SlotMode, Value, Values};

use super::domain::{Chord, Input, Request};
use super::engine::{Bindings, Child, Frame, Module, Placement, Resolved};
use super::handler::Sink;

/// Tên của cửa sổ, gốc của mọi chuỗi cắm.
pub const WINDOW: &str = "window";
/// Bề rộng mặc định của panel hai bên khi module không khai `width`.
const SIDE_WIDTH: f32 = 230.0;
/// Thời gian việc nền được dùng trong một khung hình. Đủ nhỏ để giao diện không đứng.
const TICK_BUDGET: Duration = Duration::from_millis(8);
/// Số yêu cầu tối đa trong một lượt xử lý. Vượt quá thì bỏ phần còn lại.
pub const LIMIT: usize = 32;

pub struct Shell {
    registry: Registry,
    /// Module theo tên. Khung gọi chúng qua `Module`, không gọi nhau trực tiếp.
    modules: BTreeMap<String, Box<dyn Module>>,
    /// Tên mọi module của app.
    names: Vec<String>,
    /// Module đã bị đóng trong ổ `All`.
    hidden: BTreeSet<String>,
    /// Lựa chọn trong ổ `One` và `AtMostOne`: (module chứa, ổ) → module đang hiện.
    chosen: BTreeMap<(String, String), String>,
    pub top: Option<String>,
    pub focus: String,
    pub notice: Option<(String, bool)>,
    /// Chữ bộ gõ đang soạn.
    preedit: String,
    bindings: Option<Box<dyn Bindings>>,
    /// Một module vừa gửi yêu cầu trong lúc vẽ, tức là cần vẽ thêm một khung hình.
    changed: bool,
    queue: VecDeque<Request>,
    /// Yêu cầu khung không tự xử lý (`Run`, `Copy`, `Quit`), chờ app lấy ra.
    pub outbox: Vec<Request>,
}

impl Shell {
    pub fn new(registry: Registry, names: Vec<String>) -> Self {
        Self {
            registry,
            modules: BTreeMap::new(),
            names,
            hidden: BTreeSet::new(),
            chosen: BTreeMap::new(),
            top: None,
            focus: WINDOW.into(),
            notice: None,
            preedit: String::new(),
            bindings: None,
            changed: false,
            queue: VecDeque::new(),
            outbox: Vec::new(),
        }
    }

    /// Cài module: đưa cho nó giá trị attribute, và ẩn nếu chỗ cắm ghi `open = false`.
    pub fn install(&mut self, name: &str, mut module: Box<dyn Module>) {
        let id = EntityId::main(name);
        if let Ok(values) = self.registry.resolved(&id) {
            module.configure(&values);
        }
        if self.registry.place_of(&id).is_some_and(|relation| relation.values.get("open") == Some(&Value::Flag(false))) {
            self.hidden.insert(name.into());
        }
        self.modules.insert(name.into(), module);
    }

    /// Chuyển module sang ổ khác trong lúc chạy. Sai thì giữ chỗ cũ.
    pub fn set_place(&mut self, name: &str, target: &str, slot: &str) {
        let errors = self.registry.apply_layout(&[LayoutEntry::new(name).place(target, slot)], &[]);
        if let Some((module, error)) = errors.first() {
            self.notice = Some((format!("{module}: {}", crate::notice::entity_error(error)), true));
        }
        self.changed = true;
    }

    /// Giá trị attribute đang dùng của một module.
    pub fn values(&self, name: &str) -> Values {
        self.registry.resolved(&EntityId::main(name)).unwrap_or_default()
    }

    /// Đặt giá trị rồi báo lại cho module.
    fn configure(&mut self, name: &str, key: &str, value: Value) {
        let id = EntityId::main(name);
        if self.registry.set(&id, key, value).is_err() {
            return;
        }
        let values = self.values(name);
        if let Some(module) = self.modules.get_mut(name) {
            module.configure(&values);
        }
        self.changed = true;
    }

    /// Mọi module đang cắm mà còn ít nhất một chỗ khác để cắm.
    fn places(&self) -> Vec<Placement> {
        let parents: Vec<String> = std::iter::once(WINDOW.to_string()).chain(self.modules.keys().cloned()).collect();
        self.modules
            .keys()
            .filter_map(|name| {
                let (target, slot) = self.place(name)?;
                let extended_type = self.registry.extended_type(name)?;
                let options: Vec<String> = parents
                    .iter()
                    // Không cắm vào chính mình hoặc vào thứ đang nằm trong mình.
                    .filter(|parent| !self.inside(parent, name))
                    .filter_map(|parent| Some((parent, self.registry.extended_type(parent)?)))
                    .flat_map(|(parent, holder)| {
                        holder
                            .slots
                            .iter()
                            .filter(|slot| extended_type.fits.contains(&slot.accepts))
                            .map(move |slot| format!("{parent}.{}", slot.key))
                    })
                    .collect();
                (options.len() > 1).then(|| Placement {
                    name: name.clone(),
                    title: label(&extended_type.title),
                    current: format!("{target}.{slot}"),
                    options,
                })
            })
            .collect()
    }

    /// `name` có phải là `outer` hoặc đang nằm trong `outer` không.
    fn inside(&self, name: &str, outer: &str) -> bool {
        let mut current = Some(name.to_string());
        while let Some(module) = current {
            if module == outer {
                return true;
            }
            current = self.place(&module).map(|(parent, _)| parent);
        }
        false
    }

    /// Chọn module trong ổ của nó. Không đụng tới focus và ô đang mở.
    fn reveal(&mut self, name: &str) {
        if let Some((parent, slot)) = self.place(name)
            && self.mode(&parent, &slot) != Some(SlotMode::All)
        {
            self.chosen.insert((parent, slot), name.into());
        }
    }

    /// Module ở ổ giữa nhưng không phải thứ đang hiện ở đó.
    fn behind_center(&self, name: &str) -> bool {
        self.place(name).is_some_and(|(parent, slot)| parent == WINDOW && slot == "center")
            && self.center().as_deref() != Some(name)
    }

    #[cfg(test)]
    pub fn module<T: Module + 'static>(&self, name: &str) -> Option<&T> {
        self.modules.get(name)?.as_any()?.downcast_ref()
    }

    #[cfg(test)]
    pub fn module_mut<T: Module + 'static>(&mut self, name: &str) -> Option<&mut T> {
        self.modules.get_mut(name)?.as_any_mut()?.downcast_mut()
    }

    /// Module đang giữ bàn phím dù không có focus.
    fn captor(&self) -> Option<String> {
        self.modules.iter().find(|(_, module)| module.captures()).map(|(name, _)| name.clone())
    }

    pub fn bind(&mut self, bindings: Box<dyn Bindings>) {
        self.bindings = Some(bindings);
    }

    /// Trước mỗi phím hoặc lệnh, mọi module được báo.
    fn key_started(&mut self) {
        for module in self.modules.values_mut() {
            module.key_started();
        }
    }

    /// Chạy lệnh theo mục 6.5. `owner` là module khai báo lệnh. Lệnh `focused` đi qua ô lệnh,
    /// module đang giữ bàn phím và module đang focus trước.
    pub fn run_command(&mut self, name: &str, owner: &str, focused: bool) {
        // Thoát chạy được cả khi ô lệnh đang mở, nên không qua bước hỏi `accepts`.
        if name == "app.quit" {
            self.outbox.push(Request::Quit);
            return;
        }
        let captor = self.captor();
        // Ô lệnh đang mở không nhận lệnh này: bỏ qua, giữ thông báo.
        let refused = self
            .top
            .as_ref()
            .or(captor.as_ref())
            .and_then(|top| self.modules.get(top))
            .is_some_and(|module| !module.accepts(name));
        if refused {
            return;
        }
        self.notice = None;
        let mut order: Vec<String> = Vec::new();
        if focused {
            order.extend(self.top.clone());
            order.extend(captor);
            order.push(self.focus.clone());
        }
        order.push(owner.to_string());
        let replies =
            order.iter().find_map(|target| self.modules.get_mut(target).and_then(|module| module.command(name)));
        for reply in replies.unwrap_or_default() {
            self.push(reply);
        }
    }

    /// Lệnh do một module nhờ chạy (`Request::Run`), đi theo bảng phím như khi bấm phím.
    pub fn run_named(&mut self, name: &'static str) {
        let route = self.bindings.as_ref().map_or(Resolved::Nothing, |bindings| bindings.route(name));
        if let Resolved::Command { name, owner, focused } = route {
            self.run_command(name, owner, focused);
        }
    }

    /// App vừa lấy `Request::Quit` ra: giao cho module nhận `app.quit`.
    pub fn run_named_quit(&mut self) {
        let route = self.bindings.as_ref().map_or(Resolved::Nothing, |bindings| bindings.route("app.quit"));
        if let Resolved::Command { name, owner, .. } = route {
            let replies = self.modules.get_mut(owner).and_then(|module| module.command(name));
            for reply in replies.unwrap_or_default() {
                self.push(reply);
            }
        }
    }

    /// Việc nền của các module đang hiện, tối đa `TICK_BUDGET`. `true` nghĩa là còn việc.
    pub fn tick(&mut self) -> bool {
        let visible: Vec<String> = self.modules.keys().filter(|name| self.visible(name)).cloned().collect();
        let started = Instant::now();
        loop {
            let mut more = false;
            for name in &visible {
                if let Some(module) = self.modules.get_mut(name) {
                    more |= module.tick();
                }
            }
            if !more || started.elapsed() >= TICK_BUDGET {
                return more;
            }
        }
    }

    /// Thứ tự vẽ: module cắm trong `window` theo `DRAW_ORDER` (đáy trước, giữa sau, nổi cuối),
    /// rồi module chưa cắm vào đâu vẽ sau cùng.
    /// Module con (cắm trong một module khác) không nằm ở đây: module chứa tự vẽ chúng.
    pub fn draw_order(&self) -> Vec<String> {
        let mut order: Vec<String> = Vec::new();
        let window = EntityId::main(WINDOW);
        for slot in super::view::DRAW_ORDER {
            for name in self.placed(&window, slot) {
                if !order.contains(&name) {
                    order.push(name);
                }
            }
        }
        for name in self.modules.keys() {
            let placed = self.registry.place_of(&EntityId::main(name)).is_some();
            if !placed && !order.contains(name) {
                order.push(name.clone());
            }
        }
        order
    }

    /// Ngữ cảnh để lọc relation: hiện chỉ có module đang hiện ở ổ giữa.
    fn context(&self) -> Values {
        self.center().map(|name| ("center".to_string(), Value::Text(name))).into_iter().collect()
    }

    /// Relation ghi `center` thì chỉ có hiệu lực khi ổ giữa đang là module đó.
    fn fits_center(&self, name: &str) -> bool {
        let wanted = self.registry.place_of(&EntityId::main(name)).and_then(|relation| relation.values.get("center"));
        match wanted {
            Some(Value::Text(center)) => self.center().as_ref() == Some(center),
            _ => true,
        }
    }

    /// Module đang cắm trong một ổ, theo thứ tự của registry, chỉ những module đã cài.
    fn placed(&self, target: &EntityId, slot: &str) -> Vec<String> {
        match self.registry.related(target, slot, &self.context()) {
            Ok(relations) => relations
                .into_iter()
                .map(|relation| relation.entity.extended_type.clone())
                .filter(|name| self.modules.contains_key(name))
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Vẽ mọi module đang hiện theo `draw_order`. Module ở hai bên cửa sổ được khung bọc trong panel
    /// kéo giãn được. Trả `true` khi cần vẽ thêm một khung hình.
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        for name in self.draw_order() {
            let place = self.place(&name);
            if place.is_some() && !self.visible(&name) {
                continue;
            }
            match place.as_ref().map(|(parent, slot)| (parent.as_str(), slot.as_str())) {
                Some((WINDOW, side @ ("left" | "right"))) => {
                    let id = name.clone();
                    let panel = if side == "left" { egui::Panel::left(id) } else { egui::Panel::right(id) };
                    let values = self.registry.resolved(&EntityId::main(&name)).ok();
                    let width = match values.and_then(|values| values.get("width").cloned()) {
                        Some(Value::Number(width)) => width as f32,
                        _ => SIDE_WIDTH,
                    };
                    panel
                        .resizable(true)
                        .default_size(width)
                        .frame(egui::Frame::new().fill(crate::theme::palette().background))
                        .show(ui, |ui| self.draw_module(&name, ui));
                }
                _ => self.draw_module(&name, ui),
            }
        }
        std::mem::take(&mut self.changed)
    }

    /// Vẽ một module, và để nó vẽ con qua `ModuleFrame`. Module được lấy ra khi vẽ để mượn `self`.
    fn draw_module(&mut self, name: &str, ui: &mut egui::Ui) {
        let Some(mut module) = self.modules.remove(name) else {
            return;
        };
        let replies = {
            let mut frame = ModuleFrame { shell: self, parent: name.to_string() };
            module.view(ui, &mut frame)
        };
        self.modules.insert(name.to_string(), module);
        self.changed |= !replies.is_empty();
        for reply in replies {
            self.push(reply);
        }
    }

    fn send(&mut self, input: &Input) {
        let target = self.top.clone().or_else(|| self.captor()).unwrap_or_else(|| self.focus.clone());
        let replies = self.modules.get_mut(&target).map(|module| module.handle(input)).unwrap_or_default();
        for reply in replies {
            self.push(reply);
        }
    }

    /// Chỗ cắm của module: (tên module chứa, tên ổ).
    fn place(&self, name: &str) -> Option<(String, String)> {
        self.registry
            .place_of(&EntityId::main(name))
            .map(|relation| (relation.target.extended_type.clone(), relation.slot.clone()))
    }

    fn mode(&self, parent: &str, slot: &str) -> Option<SlotMode> {
        self.registry
            .extended_type(parent)?
            .slots
            .iter()
            .find(|candidate| candidate.key == slot)
            .map(|candidate| candidate.mode)
    }

    /// Module đang hiện trong ổ `One` hoặc `AtMostOne`. `One` mặc định là thứ đứng đầu theo `order`.
    fn chosen_in(&self, parent: &str, slot: &str) -> Option<String> {
        if let Some(name) = self.chosen.get(&(parent.into(), slot.into())) {
            return Some(name.clone());
        }
        match self.mode(parent, slot)? {
            SlotMode::One => self
                .registry
                .related(&EntityId::main(parent), slot, &Values::new())
                .ok()?
                .first()
                .map(|relation| relation.entity.extended_type.clone()),
            _ => None,
        }
    }

    /// Module có đang hiện trên màn hình không: không bị đóng, mọi thứ chứa nó đều hiện, và nó được chọn trong ổ của nó.
    pub fn visible(&self, name: &str) -> bool {
        if name == WINDOW {
            return true;
        }
        if self.hidden.contains(name) || !self.fits_center(name) {
            return false;
        }
        let Some((parent, slot)) = self.place(name) else {
            return false;
        };
        if !self.visible(&parent) {
            return false;
        }
        match self.mode(&parent, &slot) {
            Some(SlotMode::All) => true,
            Some(SlotMode::AtMostOne) => self.top.as_deref() == Some(name),
            Some(_) => self.chosen_in(&parent, &slot).as_deref() == Some(name),
            None => false,
        }
    }

    /// Đưa yêu cầu vào hàng đợi rồi xử lý hết.
    pub fn push(&mut self, request: Request) {
        self.queue.push_back(request);
        self.pump();
    }

    fn pump(&mut self) {
        let mut handled = 0;
        while let Some(request) = self.queue.pop_front() {
            handled += 1;
            if handled > LIMIT {
                self.queue.clear();
                self.notice = Some((t("window.error.too_many").into(), true));
                break;
            }
            self.apply(request);
        }
    }

    fn apply(&mut self, request: Request) {
        match request {
            Request::Show(name) => self.show(&name),
            Request::Focus(name) => {
                if !self.behind_center(&name) {
                    self.focus = name;
                }
            }
            Request::Reveal(name) => self.reveal(&name),
            Request::Configure { name, key, value } => self.configure(&name, &key, value),
            Request::Place { name, target, slot } => self.set_place(&name, &target, &slot),
            Request::Close(name) => self.close(&name),
            Request::Toggle(name) => self.toggle(&name),
            Request::Notify { text, is_error } => self.notice = Some((text, is_error)),
            other @ (Request::Run(_) | Request::Copy(_) | Request::Quit) => self.outbox.push(other),
        }
    }

    /// Hiện module và mọi thứ chứa nó. Chọn nó trong ổ `One`/`AtMostOne` của chỗ cắm.
    fn show(&mut self, name: &str) {
        if name == WINDOW || self.place(name).is_none() {
            return;
        }
        let before: BTreeSet<String> = self.modules.keys().filter(|module| self.visible(module)).cloned().collect();
        let mut outer = name.to_string();
        while let Some((parent, _)) = self.place(&outer)
            && parent != WINDOW
        {
            outer = parent;
        }
        if self.place(&outer).is_some_and(|(_, slot)| slot != "center") {
            self.chosen.remove(&(WINDOW.to_string(), "center".to_string()));
        }
        let mut current = name.to_string();
        while let Some((parent, slot)) = self.place(&current) {
            self.hidden.remove(&current);
            if self.mode(&parent, &slot) != Some(SlotMode::All) {
                self.chosen.insert((parent.clone(), slot), current.clone());
            }
            current = parent;
        }
        self.hidden.remove(name);
        let own_mode = self
            .place(name)
            .and_then(|(parent, slot)| self.mode(&parent, &slot));
        if own_mode == Some(SlotMode::AtMostOne) {
            self.set_top(Some(name.into()));
        } else {
            self.set_top(None);
            self.focus = name.into();
        }
        // Đổi area giữa thì phím không được ở lại module vừa bị che.
        if self.behind_center(&self.focus) {
            self.focus = self.center().unwrap_or_else(|| WINDOW.into());
        }
        let appeared: Vec<String> =
            self.modules.keys().filter(|module| !before.contains(*module) && self.visible(module)).cloned().collect();
        for module in appeared {
            let replies = self.modules.get_mut(&module).map(|m| m.shown()).unwrap_or_default();
            self.queue.extend(replies);
        }
        if let Some(module) = self.modules.get_mut(name) {
            module.activated();
        }
    }

    fn set_top(&mut self, next: Option<String>) {
        let old = std::mem::replace(&mut self.top, next);
        if old != self.top
            && let Some(module) = old.and_then(|name| self.modules.get_mut(&name))
        {
            module.dismissed();
        }
    }

    /// Đóng module. Nếu nó là `top` thì chỉ bỏ ô nổi. Nếu đang có focus thì focus về module ở area giữa.
    fn close(&mut self, name: &str) {
        if self.top.as_deref() == Some(name) {
            self.set_top(None);
            return;
        }
        // Ô lệnh không phải `top` thì vốn đã không hiện.
        if self.place(name).and_then(|(parent, slot)| self.mode(&parent, &slot)) == Some(SlotMode::AtMostOne) {
            return;
        }
        self.hidden.insert(name.into());
        let mut current = Some(self.focus.clone());
        while current.as_deref().is_some_and(|module| module != name) {
            current = current.and_then(|module| self.place(&module)).map(|(parent, _)| parent);
        }
        if current.is_some() {
            self.focus = self.chosen_in(WINDOW, "center").unwrap_or_else(|| WINDOW.into());
        }
    }

    /// Đang hiện thì đóng hoặc đổi thứ ở ô của cửa sổ chứa nó. Đang ẩn thì hiện.
    fn toggle(&mut self, name: &str) {
        if !self.visible(name) {
            self.show(name);
            return;
        }
        // Tìm tổ tiên cắm thẳng vào cửa sổ.
        let mut outer = name.to_string();
        while let Some((parent, _)) = self.place(&outer) {
            if parent == WINDOW {
                break;
            }
            outer = parent;
        }
        let Some((_, slot)) = self.place(&outer) else {
            return;
        };
        match self.mode(WINDOW, &slot) {
            // Ổ `All` và ổ nổi (`AtMostOne`) đều đóng khi bấm lại. Ổ chọn một thì đổi module.
            Some(SlotMode::All | SlotMode::AtMostOne) => self.close(&outer),
            Some(_) => {
                // Ổ chọn một: hiện module đầu tiên của ổ, trừ khi đó đã là module đang hiện.
                let first = self
                    .registry
                    .related(&EntityId::main(WINDOW), &slot, &Values::new())
                    .ok()
                    .and_then(|list| list.first().map(|relation| relation.entity.extended_type.clone()));
                if let Some(first) = first {
                    self.show(&first);
                }
            }
            None => {}
        }
    }

    /// Tiêu đề cửa sổ do module ở ổ giữa đặt.
    pub fn window_title(&self) -> Option<String> {
        self.modules.get(&self.center()?)?.window_title()
    }

    /// Module đang hiện ở ổ giữa của cửa sổ, để focus trở về đó.
    pub fn center(&self) -> Option<String> {
        self.chosen_in(WINDOW, "center")
    }
}

/// `Frame` của một lần vẽ: nhớ module đang vẽ để tìm con của nó.
struct ModuleFrame<'a> {
    shell: &'a mut Shell,
    parent: String,
}

impl Frame for ModuleFrame<'_> {
    fn preedit(&self) -> &str {
        &self.shell.preedit
    }

    fn focused(&self) -> bool {
        self.shell.top.is_none() && self.shell.captor().is_none() && self.shell.focus == self.parent
    }

    fn can_click(&self) -> bool {
        !self.shell.top.as_ref().and_then(|top| self.shell.modules.get(top)).is_some_and(|module| module.modal())
    }

    fn list(&self, slot: &str) -> Vec<Child> {
        let (parent, slot) = slot.split_once('.').unwrap_or((self.parent.as_str(), slot));
        self.shell
            .placed(&EntityId::main(parent), slot)
            .into_iter()
            .map(|name| Child {
                title: self.shell.registry.extended_type(&name).map_or_else(|| name.clone(), |t| label(&t.title)),
                is_active: self.shell.visible(&name),
                name,
            })
            .collect()
    }

    fn places(&self) -> Vec<Placement> {
        self.shell.places()
    }

    fn suggestions(&self, key: &str) -> Option<Vec<String>> {
        self.shell.modules.values().find_map(|module| module.suggestions(key))
    }

    fn view(&mut self, slot: &str, ui: &mut egui::Ui) {
        let target = EntityId::main(&self.parent);
        for name in self.shell.placed(&target, slot) {
            if self.shell.visible(&name) {
                self.shell.draw_module(&name, ui);
            }
        }
    }
}

impl Sink for Shell {
    fn preedit_mut(&mut self) -> &mut String {
        &mut self.preedit
    }

    fn takes(&self, chord: &Chord) -> bool {
        self.bindings.as_ref().is_some_and(|bindings| bindings.takes(chord))
    }

    fn chord(&mut self, chord: Chord) {
        self.key_started();
        let resolved = self.bindings.as_mut().map_or(Resolved::Nothing, |bindings| bindings.resolve(&chord));
        if let Resolved::Command { name, owner, focused } = resolved {
            self.run_command(name, owner, focused);
        }
    }

    fn input(&mut self, input: Input) {
        self.key_started();
        self.send(&input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Module giả: nhận đúng một lệnh, và có thể từ chối mọi lệnh.
    struct Fake {
        answers: Option<&'static str>,
        accepts_any: bool,
    }

    impl Module for Fake {
        fn command(&mut self, name: &str) -> Option<Vec<Request>> {
            self.answers.filter(|_| name == "edit.undo").map(|text| vec![Request::Notify { text: text.into(), is_error: false }])
        }
        fn accepts(&self, _command: &str) -> bool {
            self.accepts_any
        }
    }

    use yisus_core_entity::{Attribute, AttributeSet, Entity, Extension, ExtendedType, Relation, Slot, ValueType};

    fn order() -> Attribute {
        Attribute::new("order", "Thứ tự", ValueType::Number { min: 0, max: 1000 }, 100).metric()
    }

    fn module(key: &str, fits: &[&str], slots: Vec<Slot>) -> Extension {
        let mut extended = ExtendedType::new(key, key, fits, AttributeSet::new(key, key, vec![]));
        extended.slots = slots;
        let mut extension = Extension::new(key);
        extension.types = vec![extended];
        extension.entities = vec![Entity::new(EntityId::main(key))];
        extension
    }

    fn slot(key: &str, accepts: &str, mode: SlotMode) -> Slot {
        Slot::new(key, accepts, mode, AttributeSet::new("place", "Chỗ cắm", vec![order()]))
    }

    /// Cửa sổ có left (tất cả), center (chọn một). sidebar cắm vào left; explorer và folder_search cắm vào sidebar.body (chọn một).
    /// file_view và settings cắm vào center.
    fn shell() -> Shell {
        let mut registry = Registry::default();
        registry
            .install(module("window", &[], vec![slot("left", "view", SlotMode::All), slot("center", "view", SlotMode::One)]))
            .unwrap();
        registry
            .install(module("sidebar", &["view"], vec![slot("body", "view", SlotMode::One)]))
            .unwrap();
        for name in ["explorer", "folder_search", "file_view", "settings"] {
            registry.install(module(name, &["view"], vec![])).unwrap();
        }
        let place = |registry: &mut Registry, name: &str, target: &str, slot: &str, order_value: i64| {
            registry
                .relate(Relation::new(EntityId::main(name), EntityId::main(target), slot).with("order", order_value))
                .unwrap();
        };
        place(&mut registry, "sidebar", WINDOW, "left", 1);
        place(&mut registry, "explorer", "sidebar", "body", 1);
        place(&mut registry, "folder_search", "sidebar", "body", 2);
        place(&mut registry, "file_view", WINDOW, "center", 1);
        place(&mut registry, "settings", WINDOW, "center", 2);
        let names = ["sidebar", "explorer", "folder_search", "file_view", "settings"].map(String::from).to_vec();
        Shell::new(registry, names)
    }

    #[test]
    fn show_reveals_every_parent() {
        let mut shell = shell();
        shell.push(Request::Close("sidebar".into()));
        assert!(!shell.visible("explorer"));
        shell.push(Request::Show("explorer".into()));
        assert!(shell.visible("sidebar"));
        assert!(shell.visible("explorer"));
        assert_eq!(shell.focus, "explorer");
    }

    #[test]
    fn toggle_hides_the_outer_container() {
        let mut shell = shell();
        shell.push(Request::Show("explorer".into()));
        shell.push(Request::Toggle("explorer".into()));
        assert!(!shell.visible("sidebar"), "đóng khung ngoài cùng là sidebar");
        assert!(!shell.visible("explorer"));
    }

    #[test]
    fn toggle_in_the_center_returns_to_the_first() {
        let mut shell = shell();
        shell.push(Request::Show("settings".into()));
        assert!(shell.visible("settings") && !shell.visible("file_view"));
        shell.push(Request::Toggle("settings".into()));
        assert!(shell.visible("file_view"), "ổ giữa chọn một: quay về module đầu tiên");
    }

    #[test]
    fn close_returns_focus_to_the_center() {
        let mut shell = shell();
        shell.push(Request::Show("explorer".into()));
        assert_eq!(shell.focus, "explorer");
        shell.push(Request::Close("explorer".into()));
        assert_eq!(shell.focus, "file_view");
    }

    #[test]
    fn requests_stop_at_the_limit() {
        let mut shell = shell();
        for _ in 0..(LIMIT + 8) {
            shell.queue.push_back(Request::Focus("file_view".into()));
        }
        shell.pump();
        assert_eq!(shell.notice, Some((t("window.error.too_many").into(), true)));
        assert!(shell.queue.is_empty());
    }

    #[test]
    fn run_and_copy_are_left_for_the_app() {
        let mut shell = shell();
        shell.push(Request::Run("file.save"));
        assert_eq!(shell.outbox, vec![Request::Run("file.save")]);
    }

    #[test]
    fn blocked_command_keeps_the_notice() {
        let mut shell = shell();
        shell.push(Request::Notify { text: "còn".into(), is_error: false });
        shell.install("command_box", Box::new(Fake { answers: None, accepts_any: false }));
        shell.top = Some("command_box".into());
        shell.run_command("edit.undo", "file_view", true);
        assert_eq!(shell.notice, Some(("còn".into(), false)), "ô lệnh từ chối thì thông báo phải còn");
    }

    #[test]
    fn focused_command_falls_through_to_the_module_below() {
        let mut shell = shell();
        shell.install("command_box", Box::new(Fake { answers: None, accepts_any: true }));
        shell.install("file_view", Box::new(Fake { answers: Some("đã hoàn tác"), accepts_any: true }));
        shell.top = Some("command_box".into());
        shell.focus = "file_view".into();
        shell.run_command("edit.undo", "file_view", true);
        assert_eq!(shell.notice, Some(("đã hoàn tác".into(), false)));
    }

    /// Bố cục đầy đủ: status_bar ở đáy, sidebar bên trái, file_view giữa, unsaved_dialog nổi.
    /// `unplaced` không cắm vào đâu nên vẽ cuối cùng.
    #[test]
    fn modules_draw_bottom_then_left_then_center_then_float_then_unplaced() {
        let mut shell = Shell::new(crate::window::catalog::registry(None).0, vec![]);
        for name in ["file_view", "unsaved_dialog", "sidebar", "status_bar", "unplaced"] {
            shell.install(name, Box::new(Fake { answers: None, accepts_any: false }));
        }
        let order = shell.draw_order();
        let at = |name: &str| order.iter().position(|n| n == name).expect(name);
        assert!(at("status_bar") < at("sidebar"));
        assert!(at("sidebar") < at("file_view"));
        assert!(at("file_view") < at("unsaved_dialog"));
        assert_eq!(order.last().map(String::as_str), Some("unplaced"));
    }

    /// Module con (breadcrumb, notice, cursor_info) cắm trong `status_bar`, không nằm trong thứ tự cấp cửa sổ.
    #[test]
    fn children_of_a_container_are_not_drawn_at_the_window_level() {
        let mut shell = Shell::new(crate::window::catalog::registry(None).0, vec![]);
        for name in ["status_bar", "breadcrumb", "notice", "cursor_info"] {
            shell.install(name, Box::new(Fake { answers: None, accepts_any: false }));
        }
        let order = shell.draw_order();
        assert_eq!(order, vec!["status_bar".to_string()]);
    }

    /// Chỉ sửa layout là đổi được chỗ: cho `notice` đứng trước `breadcrumb`.
    #[test]
    fn a_user_layout_swaps_the_status_bar_children() {
        let dir = std::env::temp_dir().join(format!("yisus-layout-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("layout.json");
        std::fs::write(&file, r#"{ "notice": { "plug": "status_bar.left", "order": 0 } }"#).unwrap();
        let order_of = |user: Option<&std::path::Path>| {
            let (registry, errors) = crate::window::catalog::registry(user);
            assert!(errors.is_empty(), "{errors:?}");
            let mut shell = Shell::new(registry, vec![]);
            for name in ["breadcrumb", "notice"] {
                shell.install(name, Box::new(Fake { answers: None, accepts_any: false }));
            }
            shell.placed(&EntityId::main("status_bar"), "left")
        };
        assert_eq!(order_of(None), ["breadcrumb", "notice"]);
        assert_eq!(order_of(Some(&file)), ["notice", "breadcrumb"]);
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
