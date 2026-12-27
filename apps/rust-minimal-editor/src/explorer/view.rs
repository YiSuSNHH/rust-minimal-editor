use crate::i18n::{t, tf};
use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, Rect, RichText, Sense, pos2, vec2};
use editor::{Explorer, FolderEditor, GitChange, Mark, Notice, StoreError, folder_mark, merge_file_status};

use super::engine::Disk;
use yisus_core_entity::{Value, Values};

use crate::git_status::engine::Watch;
use crate::language;
use crate::shared::{self, Shared};
use crate::theme;
use crate::window::domain::{Input, Motion, Request};
use crate::window::engine::{Frame, Module};
use crate::window::view::set_ime;

pub const NAME: &str = "explorer";
const ROW: f32 = 22.0;
const ICON: f32 = 16.0;
const INDENT: f32 = 14.0;
/// Chiều cao của câu hỏi xóa.
const CONFIRM: f32 = 60.0;

/// Việc đang hỏi ngay trong cây. Mất focus thì bỏ.
enum Ask {
    /// Đặt tên mục mới trong `parent`.
    Name { parent: PathBuf, is_dir: bool, name: String },
    /// Xác nhận chuyển vào thùng rác.
    Trash(PathBuf),
}

/// Mục trong menu chuột phải.
enum Action {
    New { is_dir: bool, at_root: bool },
    Trash,
}

pub struct ExplorerPanel {
    bench: Shared,
    /// Tạo và bỏ mục. Test thay bằng bản không đụng thùng rác thật.
    pub folder: Box<dyn FolderEditor>,
    ask: Option<Ask>,
    /// Menu chuột phải mở trên một dòng (`true`) hay trên chỗ trống.
    menu_on_row: bool,
    tree: Explorer,
    /// `version` của thư mục lúc đọc cây lần cuối.
    version: u64,
    scroll: f32,
    seen: Option<(usize, f32)>,
    /// Khung tới đưa mục đang chọn vào giữa cây, nếu nó đang khuất.
    center: bool,
    /// Luôn chọn file đang mở (`preferences.follow_file`).
    follow: bool,
    /// File đã chọn theo vùng soạn thảo lần trước. `None` thì lượt sau chọn lại.
    followed: Option<PathBuf>,
    had_focus: bool,
    /// Số dòng của một trang, dùng cho PageUp và PageDown.
    page: usize,
    /// Mục đang được kéo. Thả xuống thư mục khác thì chuyển vào đó.
    drag: Option<PathBuf>,
    /// Lỗi và cảnh báo của server, để tô màu explorer.
    hub: language::Shared,
    /// Thay đổi so với git của thư mục đang mở, đọc ở nền.
    git: Watch,
    /// File có chữ chưa lưu lần trước. Đổi thì đọc lại git (lưu xong hoặc vừa sửa).
    dirty_seen: BTreeSet<PathBuf>,
}

impl ExplorerPanel {
    pub fn new(bench: Shared, hub: language::Shared) -> Self {
        let tree = Explorer::new(bench.borrow().root().to_path_buf());
        Self { bench, folder: Box::new(Disk), ask: None, menu_on_row: false, tree, version: 0, scroll: 0.0, seen: None, center: false, follow: true, followed: None, had_focus: false, page: 1, drag: None, hub, git: Watch::default(), dirty_seen: BTreeSet::new() }
    }

    /// Đọc lại gốc và các nhánh đang mở. Đổi thư mục thì bỏ cây cũ.
    /// Gốc không đọc được thì giữ cây cũ và báo lỗi.
    /// File nào trong tab đang có chữ chưa lưu.
    fn dirty_paths(&self) -> BTreeSet<PathBuf> {
        self.bench
            .borrow()
            .documents()
            .into_iter()
            .filter(|(_, document)| document.is_modified())
            .map(|(path, _)| path.to_path_buf())
            .collect()
    }

    fn reload(&mut self) {
        let mut bench = self.bench.borrow_mut();
        let root = bench.root().to_path_buf();
        if self.tree.root() != root {
            self.tree = Explorer::new(root.clone());
        }
        self.version = bench.folder_version();
        if let Err(error) = editor::explorer_refresh(bench.store(), &root, &mut self.tree) {
            bench.notify(Notice::ReadDirFailed(error));
        }
        self.git.request(&root);
    }

    fn report(&self, result: Result<(), StoreError>) {
        if let Err(error) = result {
            self.bench.borrow_mut().notify(Notice::ReadDirFailed(error));
        }
    }

    /// Mở file đã chọn. Mở được thì phím về văn bản.
    fn open(&mut self, path: PathBuf) -> Vec<Request> {
        self.bench.borrow_mut().open_path(path);
        shared::follow_up(&self.bench)
    }

    fn activate(&mut self) -> Vec<Request> {
        let result = editor::explorer_activate(self.bench.borrow().store(), &mut self.tree);
        match result {
            Ok(Some(path)) => self.open(path),
            Ok(None) => Vec::new(),
            Err(error) => {
                self.report(Err(error));
                Vec::new()
            }
        }
    }

    /// Bấm vào một dòng. Đang có hộp hỏi hoặc ở trang cài đặt thì bỏ qua.
    fn click(&mut self, index: usize) -> Vec<Request> {
        if self.bench.borrow().modal() {
            return Vec::new();
        }
        self.bench.borrow_mut().other_key();
        self.ask = None;
        self.tree.select(index);
        let mut requests = vec![Request::Focus(NAME.into())];
        requests.extend(self.activate());
        requests
    }

    /// Bắt đầu đặt tên mục mới, với ô nhập nằm đúng chỗ nó sẽ hiện.
    fn begin_new(&mut self, is_dir: bool, parent: PathBuf) {
        let shown = if parent == self.tree.root() {
            Ok(())
        } else {
            editor::explorer_expand(self.bench.borrow().store(), &mut self.tree, parent.clone())
        };
        self.report(shown);
        self.ask = Some(Ask::Name { parent, is_dir, name: String::new() });
        self.seen = None;
    }

    /// File đang mở, nếu nằm trong thư mục của cây.
    fn current_file(&self) -> Option<PathBuf> {
        let bench = self.bench.borrow();
        bench.editor().path().filter(|path| path.starts_with(self.tree.root())).map(PathBuf::from)
    }

    fn selects(&self, path: &std::path::Path) -> bool {
        self.tree.selected_row().is_some_and(|row| row.path == path)
    }

    /// File đang mở vừa đổi thì mở các nhánh dẫn tới nó rồi chọn nó. Không lấy phím khỏi văn bản.
    /// File không có trong cây (ví dụ trong `.git`) thì giữ lựa chọn cũ. Trả `true` khi cây có thể đã đổi.
    fn follow_current(&mut self) -> bool {
        if !self.follow || self.ask.is_some() || self.drag.is_some() {
            return false;
        }
        let current = self.current_file();
        if current == self.followed {
            return false;
        }
        self.followed = current.clone();
        let Some(path) = current else {
            return false;
        };
        if !self.selects(&path) {
            let _ = editor::explorer_reveal(self.bench.borrow().store(), &mut self.tree, &path);
        }
        if !self.selects(&path) {
            // File vừa được tạo mà cây chưa biết: đọc lại rồi thử lần nữa.
            self.reload();
            let _ = editor::explorer_reveal(self.bench.borrow().store(), &mut self.tree, &path);
        }
        if self.selects(&path) {
            self.seen = None;
            self.center = true;
        }
        true
    }

    fn begin_trash(&mut self) {
        self.ask = self.tree.selected_row().map(|row| Ask::Trash(row.path.clone()));
    }

    /// Enter ở ô đặt tên. Lỗi thì giữ ô để sửa. File mới thì mở luôn.
    fn create(&mut self) -> Vec<Request> {
        let Some(Ask::Name { parent, is_dir, name }) = &self.ask else {
            return Vec::new();
        };
        let is_dir = *is_dir;
        let path = match editor::explorer_create(self.folder.as_ref(), parent, name, is_dir) {
            Ok(path) => path,
            Err(notice) => {
                self.bench.borrow_mut().notify(notice);
                return Vec::new();
            }
        };
        self.ask = None;
        self.reload();
        let shown = editor::explorer_reveal(self.bench.borrow().store(), &mut self.tree, &path);
        self.report(shown);
        if is_dir { Vec::new() } else { self.open(path) }
    }

    /// Thư mục nhận khi thả lên dòng `index`: chính nó nếu là thư mục, còn file thì thư mục chứa nó.
    fn drop_dir(&self, index: usize) -> PathBuf {
        let row = &self.tree.rows()[index];
        if row.is_dir {
            row.path.clone()
        } else {
            row.path.parent().map_or_else(|| self.tree.root().to_path_buf(), PathBuf::from)
        }
    }

    /// Chuyển `from` vào `dest`. Tab đang mở file đó đi theo sang chỗ mới.
    fn move_to(&mut self, from: PathBuf, dest: PathBuf) {
        match editor::explorer_move(self.folder.as_ref(), &from, &dest) {
            Ok(to) if to != from => {
                self.bench.borrow_mut().follow_move(&from, &to);
                self.reload();
                let shown = editor::explorer_reveal(self.bench.borrow().store(), &mut self.tree, &to);
                self.report(shown);
                let name = name_of(&to);
                self.bench.borrow_mut().notify(Notice::Moved { name });
            }
            Ok(_) => {}
            Err(notice) => self.bench.borrow_mut().notify(notice),
        }
    }

    /// Tab đang mở file đó vẫn giữ chữ.
    fn trash(&mut self) {
        let Some(Ask::Trash(path)) = self.ask.take() else {
            return;
        };
        let name = name_of(&path);
        let notice = match self.folder.trash(&path) {
            Ok(()) => Notice::Trashed { name },
            Err(error) => Notice::TrashFailed { name, error },
        };
        self.bench.borrow_mut().notify(notice);
        self.reload();
    }

    /// Phím khi đang hỏi.
    fn answer(&mut self, input: &Input) -> Vec<Request> {
        match (input, &mut self.ask) {
            (Input::Escape, _) => self.ask = None,
            (Input::Enter, Some(Ask::Name { .. })) => return self.create(),
            (Input::Enter, Some(Ask::Trash(_))) => self.trash(),
            (Input::Text(text) | Input::Paste(text), Some(Ask::Name { name, .. })) => {
                name.extend(text.chars().filter(|c| !c.is_control()));
            }
            (Input::Backspace, Some(Ask::Name { name, .. })) => {
                name.pop();
            }
            _ => {}
        }
        Vec::new()
    }

    /// Ô đặt tên chen vào trước dòng nào, và thụt mấy cấp.
    fn slot(&self) -> Option<(usize, usize)> {
        let Some(Ask::Name { parent, .. }) = &self.ask else {
            return None;
        };
        let above = self.tree.rows().iter().position(|row| row.path == *parent);
        Some(above.map_or((0, 0), |index| (index + 1, self.tree.rows()[index].depth + 1)))
    }

    /// Câu hỏi xóa ở đáy cây.
    fn confirm(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(Ask::Trash(path)) = &self.ask else {
            return;
        };
        ui.painter_at(rect).rect_filled(rect, 0.0, theme::palette().found);
        let text = tf("explorer.confirm_trash", &[&name_of(path)]);
        let mut answer = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(6.0)), |ui| {
            ui.add(egui::Label::new(RichText::new(text)).selectable(false).truncate());
            ui.horizontal(|ui| {
                if ui.button(t("explorer.delete_yes")).clicked() {
                    answer = Some(Input::Enter);
                }
                if ui.button(t("explorer.cancel_esc")).clicked() {
                    answer = Some(Input::Escape);
                }
            });
        });
        if let Some(answer) = answer {
            self.answer(&answer);
        }
    }
}

fn name_of(path: &std::path::Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

impl Module for ExplorerPanel {
    #[cfg(test)]
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn shown(&mut self) -> Vec<Request> {
        self.reload();
        self.followed = None;
        self.follow_current();
        Vec::new()
    }

    fn configure(&mut self, values: &Values) {
        if let Some(Value::Flag(follow)) = values.get("follow_file") {
            self.follow = *follow;
            self.followed = None;
        }
    }

    fn tick(&mut self) -> bool {
        let version = self.bench.borrow().folder_version();
        if version != self.version {
            self.reload();
        }
        // Lưu hoặc vừa sửa file thì git có thể đổi: đọc lại.
        let dirty = self.dirty_paths();
        if dirty != self.dirty_seen {
            self.dirty_seen = dirty;
            self.git.request(self.tree.root());
        }
        let followed = self.follow_current();
        // Kết quả git về muộn thì vẽ lại khung.
        self.git.poll() || followed
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        match name {
            "view.explorer" => {
                self.bench.borrow_mut().other_key();
                Some(vec![Request::Toggle(NAME.into())])
            }
            "file.new" | "folder.new" => {
                self.bench.borrow_mut().other_key();
                self.reload();
                let parent = self.tree.target_dir();
                self.begin_new(name == "folder.new", parent);
                Some(vec![Request::Show(NAME.into())])
            }
            // Lệnh soạn thảo không chạm văn bản khi phím đang ở cây thư mục.
            "edit.undo" | "edit.redo" | "edit.copy" | "edit.cut" | "edit.selectAll" => {
                self.bench.borrow_mut().other_key();
                Some(Vec::new())
            }
            _ => None,
        }
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        self.bench.borrow_mut().other_key();
        if self.ask.is_some() {
            return self.answer(input);
        }
        match input {
            Input::Delete => self.begin_trash(),
            Input::Enter => return self.activate(),
            Input::Escape => return vec![Request::Focus(crate::file_view::NAME.into())],
            Input::Move { motion, .. } => match motion {
                Motion::Up => self.tree.move_up(),
                Motion::Down => self.tree.move_down(),
                Motion::Left => self.tree.collapse(),
                Motion::WordLeft | Motion::WordRight => {}
                Motion::Right => {
                    let result = editor::explorer_open_selected(self.bench.borrow().store(), &mut self.tree);
                    self.report(result);
                }
                Motion::Home => self.tree.select(0),
                Motion::End => self.tree.select(usize::MAX),
                Motion::PageUp => self.tree.select(self.tree.selected().saturating_sub(self.page)),
                Motion::PageDown => self.tree.select(self.tree.selected() + self.page),
            },
            _ => {}
        }
        Vec::new()
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let focused = frame.focused();
        if !focused {
            self.ask = None;
        }
        // Rời cây về văn bản: chọn lại file đang mở. Nhánh vừa đóng bằng tay thì để yên.
        if std::mem::replace(&mut self.had_focus, focused) && !focused && self.follow
            && let Some(path) = self.current_file()
        {
            self.tree.select_path(&path);
        }
        let mut action = None;
        let area = ui.available_rect_before_wrap();
        let title = Rect::from_min_size(area.min, vec2(area.width(), ROW));
        // Xếp từ mép phải vào, để nút không đẩy sidebar rộng ra.
        let mut left = title.right();
        ui.scope_builder(egui::UiBuilder::new().max_rect(title.shrink2(vec2(4.0, 0.0))), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let folder = ui.small_button(t("explorer.btn_folder")).on_hover_text(t("explorer.new_folder_hint"));
                let file = ui.small_button(t("explorer.btn_file")).on_hover_text(t("explorer.new_file_hint"));
                left = file.rect.left();
                if folder.clicked() {
                    action = Some(Action::New { is_dir: true, at_root: false });
                }
                if file.clicked() {
                    action = Some(Action::New { is_dir: false, at_root: false });
                }
            });
        });
        let heading = Rect::from_min_max(title.min, pos2(left - 4.0, title.bottom()));
        ui.painter_at(heading).text(
            pos2(title.left() + 10.0, title.center().y),
            Align2::LEFT_CENTER,
            self.tree.root().file_name().map_or_else(|| "/".into(), |name| name.to_string_lossy()),
            theme::bold_font(),
            theme::palette().comment,
        );
        let foot = if matches!(self.ask, Some(Ask::Trash(_))) { CONFIRM } else { 0.0 };
        let rect = Rect::from_min_max(pos2(area.left(), title.bottom()), pos2(area.right(), area.bottom() - foot));
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        // Lỗi và cảnh báo của server, thay đổi git, và file có chữ chưa lưu.
        let marks = {
            let hub = self.hub.borrow();
            merge_file_status(hub.languages.problem_counts(), &self.git.changes)
        };
        let dirty = self.dirty_paths();
        // Ô đặt tên chiếm một dòng, các dòng từ đó trở đi lùi xuống một.
        let slot = self.slot();
        let shift = |index: usize| index + usize::from(slot.is_some_and(|(at, _)| index >= at));
        let count = self.tree.rows().len() + usize::from(slot.is_some());
        let selected = self.tree.selected();
        let anchor = slot.map_or(selected, |(at, _)| at);
        self.page = ((rect.height() / ROW) as usize).saturating_sub(1).max(1);
        if response.contains_pointer() {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        if self.seen != Some((anchor, rect.height())) {
            let top = anchor as f32 * ROW;
            let hidden = top < self.scroll || top + ROW > self.scroll + rect.height();
            self.scroll = if std::mem::take(&mut self.center) && hidden {
                top - (rect.height() - ROW) / 2.0
            } else {
                self.scroll.min(top).max(top + ROW - rect.height())
            };
            self.seen = Some((anchor, rect.height()));
        }
        self.scroll = self.scroll.clamp(0.0, (count as f32 * ROW - rect.height()).max(0.0));

        let first = ((self.scroll / ROW) as usize).saturating_sub(1);
        let last = (first + (rect.height() / ROW) as usize + 3).min(self.tree.rows().len());
        let band = |line: usize| {
            let y = rect.top() + line as f32 * ROW - self.scroll;
            Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), ROW))
        };
        for index in first..last {
            let row = &self.tree.rows()[index];
            let band = band(shift(index));
            if index == selected {
                let color = if focused { theme::palette().selected_row } else { theme::palette().current_line };
                painter.rect_filled(band, 0.0, color);
            }
            let x = rect.left() + 10.0 + row.depth as f32 * INDENT;
            // Có icon của bộ đang cắm thì vẽ icon và bỏ ký hiệu chữ. Không có thì giữ ký hiệu cũ.
            let square = Rect::from_center_size(pos2(x + ICON / 2.0, band.center().y), vec2(ICON, ICON));
            let icon = crate::icons::for_row(&row.name, row.is_dir, row.expanded)
                .is_some_and(|path| crate::icons::paint(&painter, square, path));
            let text_x = match icon {
                true => x + ICON + 4.0,
                false => x,
            };
            let marker = match (icon, row.is_dir, row.expanded) {
                (true, _, _) => "",
                (false, true, true) => "▾ ",
                (false, true, false) => "▸ ",
                (false, false, _) => "  ",
            };
            let file = if row.is_dir { None } else { marks.get(&row.path) };
            let mark = match file {
                _ if row.is_dir => folder_mark(&marks, &row.path),
                Some(status) => status.mark(),
                None => Mark::Clean,
            };
            let palette = theme::palette();
            let ink = match mark {
                Mark::Error => palette.error,
                Mark::Warning => palette.warning,
                _ => palette.ink,
            };
            painter.text(
                pos2(text_x, band.center().y),
                Align2::LEFT_CENTER,
                format!("{marker}{}", row.name),
                theme::font(),
                ink,
            );
            // Ký hiệu bên phải, từ mép vào: chữ đang sửa dở, M/U của git, số lỗi.
            let mut right = rect.right() - 8.0;
            let mut badge = |text: &str, color: Color32| {
                let placed = painter.text(pos2(right, band.center().y), Align2::RIGHT_CENTER, text, theme::font(), color);
                right = placed.left() - 6.0;
            };
            if !row.is_dir && dirty.contains(&row.path) {
                badge("●", palette.ink);
            }
            if let Some(change) = file.and_then(|status| status.git) {
                badge(
                    match change {
                        GitChange::Modified => "M",
                        GitChange::Added => "U",
                    },
                    palette.comment,
                );
            }
            if let Some(status) = file.filter(|status| status.errors > 0) {
                badge(&status.errors.to_string(), palette.error);
            }
        }
        if let (Some((at, depth)), Some(Ask::Name { is_dir, name, .. })) = (slot, &self.ask) {
            let band = band(at);
            painter.rect_filled(band, 0.0, theme::palette().found);
            let marker = if *is_dir { "▸ " } else { "  " };
            let text = painter.text(
                pos2(rect.left() + 10.0 + depth as f32 * INDENT, band.center().y),
                Align2::LEFT_CENTER,
                format!("{marker}{name}{}", frame.preedit()),
                theme::font(),
                theme::palette().ink,
            );
            let caret = Rect::from_min_size(pos2(text.right(), band.top() + 3.0), vec2(2.0, ROW - 6.0));
            painter.rect_filled(caret, 0.0, theme::palette().ink);
            set_ime(ui.ctx(), band, caret);
        }

        // Dòng dưới con trỏ chuột. `None` là chỗ trống hoặc chính ô đặt tên.
        let hit = |at: egui::Pos2| {
            let line = ((at.y - rect.top() + self.scroll) / ROW) as usize;
            let index = match slot {
                Some((at, _)) if line == at => return None,
                Some((at, _)) if line > at => line - 1,
                _ => line,
            };
            (index < self.tree.rows().len()).then_some(index)
        };
        let under = response.interact_pointer_pos().and_then(hit);
        let origin = ui.input(|i| i.pointer.press_origin()).and_then(hit);
        // Đang kéo thì viền thư mục sẽ nhận (gốc thì viền cả cây) và hiện tên mục cạnh con trỏ.
        if response.dragged()
            && let (Some(from), Some(at)) = (&self.drag, response.interact_pointer_pos())
        {
            let dest = under.map_or_else(|| self.tree.root().to_path_buf(), |index| self.drop_dir(index));
            let target = self.tree.rows().iter().position(|row| row.path == dest).map_or(rect, |index| band(shift(index)));
            let line = egui::Stroke::new(1.5, theme::palette().ink);
            painter.rect_stroke(target, 0.0, line, egui::StrokeKind::Inside);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let layer = egui::LayerId::new(egui::Order::Tooltip, response.id.with("drag"));
            let label = ui.ctx().layer_painter(layer);
            let name = label.layout_no_wrap(name_of(from), theme::font(), theme::palette().ink);
            let corner = at + vec2(14.0, 6.0);
            label.rect_filled(Rect::from_min_size(corner, name.size()).expand(4.0), 3.0, theme::palette().found);
            label.galley(corner, name, theme::palette().ink);
        }
        if response.drag_started() && !self.bench.borrow().modal() && self.ask.is_none() {
            self.drag = origin.map(|index| self.tree.rows()[index].path.clone());
        }
        if response.drag_stopped()
            && let Some(from) = self.drag.take()
        {
            let dest = under.map_or_else(|| self.tree.root().to_path_buf(), |index| self.drop_dir(index));
            self.move_to(from, dest);
            return vec![Request::Focus(NAME.into())];
        }
        if response.secondary_clicked() {
            self.ask = None;
            self.menu_on_row = under.is_some();
            if let Some(index) = under {
                self.tree.select(index);
            }
        }
        let mut toggle = false;
        response.context_menu(|ui| {
            let mut follow = self.follow;
            if ui.checkbox(&mut follow, t("explorer.menu_follow")).clicked() {
                toggle = true;
                ui.close();
            }
            ui.separator();
            if ui.button(t("explorer.menu_new_file")).clicked() {
                action = Some(Action::New { is_dir: false, at_root: !self.menu_on_row });
            }
            if ui.button(t("explorer.menu_new_folder")).clicked() {
                action = Some(Action::New { is_dir: true, at_root: !self.menu_on_row });
            }
            if self.menu_on_row && ui.button(t("explorer.menu_delete")).clicked() {
                action = Some(Action::Trash);
            }
            if action.is_some() {
                ui.close();
            }
        });
        if toggle && frame.can_click() {
            return vec![Request::Run("explorer.follow")];
        }
        if foot > 0.0 {
            self.confirm(ui, Rect::from_min_max(pos2(area.left(), rect.bottom()), area.max));
        }

        if let Some(action) = action
            && frame.can_click()
        {
            self.bench.borrow_mut().other_key();
            match action {
                Action::New { is_dir, at_root } => {
                    let parent = if at_root { self.tree.root().to_path_buf() } else { self.tree.target_dir() };
                    self.begin_new(is_dir, parent);
                }
                Action::Trash => self.begin_trash(),
            }
            return vec![Request::Focus(NAME.into())];
        }
        if response.clicked()
            && let Some(index) = under
        {
            return self.click(index);
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use editor::Notice;

    use super::*;
    use crate::testing::App;

    fn down() -> Input {
        Input::Move { motion: Motion::Down, extend: false }
    }

    #[test]
    fn folder_opens_sidebar_and_toggle_moves_focus() {
        let mut app = App::folder("toggle");
        assert!(app.visible(NAME));
        assert_eq!(app.focus(), NAME);
        app.command("view.explorer");
        assert!(!app.visible("sidebar"));
        assert_eq!(app.focus(), crate::file_view::NAME);
        app.command("view.explorer");
        assert_eq!(app.focus(), NAME);
        app.input(down());
        app.input(Input::Enter);
        assert_eq!(app.text(), "beta\n");
        assert_eq!(app.focus(), crate::file_view::NAME);
    }

    #[test]
    fn alt_1_and_search_switch_views_without_losing_the_file() {
        let mut app = App::file("switch", "a.md");
        assert!(!app.visible("sidebar"), "mở file thì sidebar ẩn");
        app.command("view.search");
        assert!(app.visible("folder_search"));
        assert_eq!(app.focus(), "folder_search");
        app.command("view.explorer");
        assert!(app.visible(NAME) && !app.visible("folder_search"));
        assert_eq!(app.focus(), NAME);
        app.command("view.explorer");
        assert!(!app.visible("sidebar"));
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
    }

    #[test]
    fn unreadable_folder_keeps_the_tree_and_reports() {
        let mut app = App::folder("unreadable");
        app.command("view.explorer");
        app.move_folder_away();
        app.command("view.explorer");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(Notice::ReadDirFailed(_))));
        assert_eq!(app.module::<ExplorerPanel>(NAME).tree.rows().len(), 2);
    }

    /// Thay thùng rác thật bằng cách đổi tên ra ngoài thư mục.
    struct Fake;

    impl FolderEditor for Fake {
        fn create_file(&self, path: &std::path::Path) -> Result<(), StoreError> {
            Disk.create_file(path)
        }
        fn create_dir(&self, path: &std::path::Path) -> Result<(), StoreError> {
            Disk.create_dir(path)
        }
        fn rename(&self, _from: &std::path::Path, _to: &std::path::Path) -> Result<(), StoreError> {
            unreachable!()
        }
        fn trash(&self, path: &std::path::Path) -> Result<(), StoreError> {
            let bin = path.parent().unwrap().with_file_name("trash");
            std::fs::create_dir_all(&bin)?;
            Ok(std::fs::rename(path, bin.join(path.file_name().unwrap()))?)
        }
    }

    fn folder(tag: &str) -> App {
        let mut app = App::folder(tag);
        app.gui.shell.module_mut::<ExplorerPanel>(NAME).unwrap().folder = Box::new(Fake);
        app
    }

    fn names(app: &App) -> Vec<String> {
        app.module::<ExplorerPanel>(NAME).tree.rows().iter().map(|row| row.name.clone()).collect()
    }

    #[test]
    fn delete_asks_then_moves_the_selected_file_to_the_trash() {
        let mut app = folder("trash");
        app.input(Input::Delete);
        app.input(Input::Escape);
        assert!(app.dir.join("a.md").exists(), "Esc là không xóa");
        app.input(Input::Delete);
        app.draw(Vec::new());
        assert!(crate::testing::text_at(&app.draw(Vec::new()), "Xóa (Enter)").is_some());
        app.input(Input::Enter);
        assert!(!app.dir.join("a.md").exists());
        assert_eq!(names(&app), ["b.md"]);
        assert!(app.message().contains("thùng rác"), "{}", app.message());
    }

    #[test]
    fn delete_in_the_text_does_not_touch_the_file() {
        let mut app = folder("trash-text");
        app.open("a.md");
        app.input(Input::Delete);
        app.input(Input::Enter);
        assert!(app.dir.join("a.md").exists());
    }

    #[test]
    fn a_new_file_is_created_shown_and_opened() {
        let mut app = folder("new-file");
        app.press("ctrl+n");
        app.input(Input::Text("docs/ghi chú.md".into()));
        app.draw(Vec::new());
        app.input(Input::Enter);
        assert_eq!(app.path(), Some(app.dir.join("docs/ghi chú.md")));
        assert_eq!(names(&app), ["docs", "ghi chú.md", "a.md", "b.md"]);
        assert_eq!(app.focus(), crate::file_view::NAME);
    }

    #[test]
    fn a_new_folder_is_selected_and_the_next_file_goes_inside() {
        let mut app = folder("new-folder");
        app.press("ctrl+shift+n");
        app.input(Input::Text("src".into()));
        app.input(Input::Enter);
        assert!(app.dir.join("src").is_dir());
        app.command("file.new");
        app.input(Input::Text("main.rs".into()));
        app.input(Input::Enter);
        assert!(app.dir.join("src/main.rs").is_file());
    }

    #[test]
    fn a_taken_or_unsafe_name_keeps_the_box_open() {
        let mut app = folder("new-taken");
        app.command("file.new");
        app.input(Input::Text("a.md".into()));
        app.input(Input::Enter);
        assert!(app.message().contains("đã có"), "{}", app.message());
        assert_eq!(std::fs::read_to_string(app.dir.join("a.md")).unwrap(), "alpha\n");
        for _ in 0..4 {
            app.input(Input::Backspace);
        }
        app.input(Input::Text("../ra-ngoai".into()));
        app.input(Input::Enter);
        assert!(!app.dir.with_file_name("ra-ngoai").exists());
        assert!(app.module::<ExplorerPanel>(NAME).ask.is_some());
    }

    #[test]
    fn the_new_file_button_and_the_command_from_the_text_both_work() {
        let mut app = folder("new-button");
        app.draw(Vec::new());
        let at = crate::testing::text_at(&app.draw(Vec::new()), "+ File").unwrap();
        app.click(at + vec2(4.0, 4.0));
        app.input(Input::Text("c.md".into()));
        app.input(Input::Enter);
        assert!(app.dir.join("c.md").is_file());

        let mut app = App::file("new-hidden", "a.md");
        app.command("file.new");
        app.draw(Vec::new());
        app.input(Input::Text("d.md".into()));
        app.input(Input::Enter);
        assert!(app.dir.join("d.md").is_file(), "sidebar đang đóng thì mở ra để đặt tên");
        assert_eq!(app.text(), "");
    }

    #[test]
    fn the_sidebar_keeps_its_width_from_frame_to_frame() {
        let mut app = folder("width");
        app.draw(Vec::new());
        let first = crate::testing::text_at(&app.draw(Vec::new()), "+ File").unwrap();
        for _ in 0..5 {
            app.draw(Vec::new());
        }
        assert_eq!(crate::testing::text_at(&app.draw(Vec::new()), "+ File"), Some(first));
    }

    /// Thư mục thật có `sub/`, `a.md`, `b.md`.
    fn folder_on_disk(tag: &str) -> App {
        let mut app = App::folder(tag);
        app.press("ctrl+shift+n");
        app.input(Input::Text("sub".into()));
        app.input(Input::Enter);
        app.draw(Vec::new());
        app
    }

    fn row(app: &mut App, text: &str) -> egui::Pos2 {
        crate::testing::text_at(&app.draw(Vec::new()), text).unwrap() + vec2(20.0, 5.0)
    }

    #[test]
    fn dragging_a_file_onto_a_folder_moves_it_on_disk() {
        let mut app = folder_on_disk("drag-move");
        let (from, to) = (row(&mut app, "  b.md"), row(&mut app, "▸ sub"));
        app.drag(from, to);
        assert!(app.dir.join("sub/b.md").is_file());
        assert!(!app.dir.join("b.md").exists());
    }

    #[test]
    fn dragging_an_open_file_moves_it_and_the_tab_follows() {
        let mut app = folder_on_disk("drag-open");
        let (from, to) = (row(&mut app, "  b.md"), row(&mut app, "▸ sub"));
        app.click(from);
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
        app.drag(from, to);
        assert!(app.dir.join("sub/b.md").is_file(), "{}", app.message());
        assert_eq!(app.path(), Some(app.dir.join("sub/b.md")));
        app.input(Input::Escape);
        app.input(Input::Text("x".into()));
        app.command("file.save");
        assert!(!app.dir.join("b.md").exists(), "lưu không được tạo lại file ở chỗ cũ");
        assert!(std::fs::read_to_string(app.dir.join("sub/b.md")).unwrap().contains('x'));
    }

    /// Chuột phải tại `at` rồi bấm mục `item` của menu.
    fn choose(app: &mut App, at: egui::Pos2, item: &str) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        app.draw(vec![egui::Event::PointerMoved(at)]);
        app.draw(vec![button(true)]);
        app.draw(vec![button(false)]);
        app.draw(Vec::new());
        let item = crate::testing::text_at(&app.draw(Vec::new()), item).unwrap();
        app.click(item + vec2(3.0, 3.0));
    }

    fn selected(app: &App) -> Option<PathBuf> {
        app.module::<ExplorerPanel>(NAME).tree.selected_row().map(|row| row.path.clone())
    }

    /// `src/deep/` có `here.rs` nằm giữa 160 file khác.
    fn deep_folder(tag: &str) -> (App, PathBuf) {
        let app = App::folder(tag);
        let deep = app.dir.join("src/deep");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("here.rs"), "").unwrap();
        for n in 0..80 {
            std::fs::write(deep.join(format!("z{n:02}.rs")), "").unwrap();
            std::fs::write(deep.join(format!("a{n:02}.rs")), "").unwrap();
        }
        (app, deep.join("here.rs"))
    }

    #[test]
    fn the_tree_always_selects_the_file_of_the_active_tab() {
        let (mut app, here) = deep_folder("follow");
        app.show(NAME);
        app.draw(Vec::new());
        app.open("src/deep/here.rs");
        app.scan();
        assert_eq!(selected(&app), Some(here.clone()), "mở các nhánh dẫn tới file");
        assert_eq!(app.focus(), "file_view", "phím vẫn ở văn bản");
        let at = row(&mut app, "  here.rs");
        assert!((200.0..450.0).contains(&at.y), "file nằm giữa cây: {at:?}");
        app.open("b.md");
        app.scan();
        assert_eq!(selected(&app), Some(app.dir.join("b.md")));
        app.press("ctrl+shift+tab");
        app.scan();
        assert_eq!(selected(&app), Some(here.clone()), "đổi tab cũng theo");
        // Đóng explorer, đổi file, rồi mở lại.
        app.press("alt+1");
        app.press("alt+1");
        app.press("alt+1");
        app.open("a.md");
        app.show(NAME);
        assert_eq!(selected(&app), Some(app.dir.join("a.md")));
        // File mới tạo từ ngoài, cây chưa biết.
        std::fs::write(app.dir.join("new.md"), "").unwrap();
        app.open("new.md");
        app.scan();
        assert_eq!(selected(&app), Some(app.dir.join("new.md")));
    }

    #[test]
    fn walking_in_the_tree_is_free_and_leaving_it_selects_the_open_file_again() {
        let mut app = App::folder("follow-walk");
        app.open("b.md");
        app.show(NAME);
        app.scan();
        app.draw(Vec::new());
        assert_eq!(selected(&app), Some(app.dir.join("b.md")));
        app.input(Input::Move { motion: Motion::Up, extend: false });
        app.scan();
        app.draw(Vec::new());
        assert_eq!(selected(&app), Some(app.dir.join("a.md")), "không bị kéo về khi đang đi trong cây");
        app.input(Input::Escape);
        app.draw(Vec::new());
        assert_eq!(selected(&app), Some(app.dir.join("b.md")));
    }

    #[test]
    fn a_click_on_a_visible_file_does_not_move_the_list() {
        let (mut app, _) = deep_folder("follow-click");
        app.open("src/deep/here.rs");
        app.show(NAME);
        app.scan();
        let at = row(&mut app, "  a75.rs");
        app.click(at);
        app.scan();
        assert_eq!(app.path().unwrap().file_name().unwrap(), "a75.rs");
        assert_eq!(row(&mut app, "  a75.rs"), at);
    }

    #[test]
    fn the_menu_turns_following_off_and_on_and_the_choice_is_saved() {
        let mut app = App::with_config("follow-menu");
        app.show(NAME);
        let at = row(&mut app, "  a.md");
        choose(&mut app, at, "Luôn chọn file đang mở");
        app.command("view.search");
        assert_eq!(app.setting("preferences.follow_file"), "false");
        let saved = std::fs::read_to_string(app.config_dir().join("settings.toml")).unwrap();
        assert!(saved.contains("follow_file = false"), "{saved}");
        app.show(NAME);
        let before = selected(&app);
        app.open("b.md");
        app.scan();
        assert_eq!(selected(&app), before, "đã tắt thì cây đứng yên");
        app.press("ctrl+alt+e");
        app.scan();
        assert_eq!(selected(&app), Some(app.dir.join("b.md")), "bật lại thì chọn ngay");
    }

    #[test]
    fn the_right_click_menu_deletes_the_row_under_the_pointer() {
        let mut app = folder("menu");
        app.draw(Vec::new());
        let at = row(&mut app, "  b.md");
        choose(&mut app, at, "Xóa");
        app.input(Input::Enter);
        assert_eq!(names(&app), ["a.md"]);
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    #[test]
    fn git_changes_and_unsaved_text_show_next_to_the_file() {
        let mut app = App::folder("git-marks");
        let root = app.dir.clone();
        git(&root, &["init", "-q"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "base"]);
        std::fs::write(root.join("a.md"), "đã sửa\n").unwrap();
        std::fs::write(root.join("mới.md"), "x").unwrap();

        app.open("b.md");
        app.input(Input::Text("x".into()));
        app.command("view.explorer");
        app.show(NAME);
        app.draw(Vec::new());
        app.scan();
        let started = std::time::Instant::now();
        loop {
            app.scan();
            let output = app.draw(Vec::new());
            if crate::testing::text_at(&output, "M").is_some() && crate::testing::text_at(&output, "U").is_some() {
                assert!(crate::testing::text_at(&output, "●").is_some(), "b.md có chữ chưa lưu thì có ●");
                break;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(20), "không thấy M và U từ git");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
