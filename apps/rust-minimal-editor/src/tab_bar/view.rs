//! Dải tab trên vùng soạn thảo. Tab có ● khi còn thay đổi chưa lưu, tự xuống dòng khi hết chỗ.

use eframe::egui::{
    self, Align2, Button, DragAndDrop, Frame, Id, LayerId, Margin, Order, PointerButton, Rect, RichText, Sense, Stroke, vec2,
};
use editor::{PaneId, Session, TabId};

use crate::document::engine::FileStore;
use crate::shared::{Shared, follow_up};
use crate::{notice, theme};
use crate::window::domain::Request;
use crate::window::engine::{Frame as ShellFrame, Module};

pub const NAME: &str = "tab_bar";

pub struct TabBar {
    pub bench: Shared,
}

impl Module for TabBar {
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn ShellFrame) -> Vec<Request> {
        show(ui, &mut self.bench.borrow_mut(), frame.can_click());
        follow_up(&self.bench)
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        let mut bench = self.bench.borrow_mut();
        match name {
            "tab.next" => bench.next_tab(),
            "tab.prev" => bench.prev_tab(),
            "tab.close" => bench.close_current_tab(),
            _ => return None,
        }
        drop(bench);
        Some(follow_up(&self.bench))
    }
}

/// Việc người dùng vừa làm trên dải tab, kèm chỉ số tab.
#[derive(Clone, Copy)]
pub enum Action {
    Click(usize),
    Close(usize),
}

impl Action {
    pub fn run(self, bench: &mut Session<FileStore>) {
        match self {
            Self::Click(index) => bench.click_tab(index),
            Self::Close(index) => bench.close_tab(index),
        }
    }
}

/// Dải tab của cả vùng soạn thảo. Khi đã chia ô thì mỗi ô tự vẽ dải tab của mình (ADR 0025).
fn show(ui: &mut egui::Ui, bench: &mut Session<FileStore>, can_click: bool) {
    let panes = bench.tabs().layout().panes();
    // Chỗ trống không phải tab: không vẽ dải tab.
    if bench.is_blank() || panes.len() > 1 {
        return;
    }
    let action = egui::Panel::top("tabs").frame(frame()).show(ui, |ui| tabs(ui, bench, panes[0], can_click)).inner;
    if let Some(action) = action {
        action.run(bench);
    }
}

fn frame() -> Frame {
    Frame::new().fill(theme::palette().current_line).inner_margin(Margin::symmetric(6, 4))
}

/// Dải tab của một ô, rộng hết ô. Trả chỗ nó chiếm. Ô đang chọn có vạch màu ở mép trên.
pub fn strip(ui: &mut egui::Ui, bench: &Session<FileStore>, pane: PaneId, can_click: bool) -> (Rect, Option<Action>) {
    let drawn = frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        tabs(ui, bench, pane, can_click)
    });
    let rect = drawn.response.rect;
    if pane == bench.tabs().active_pane() {
        ui.painter().hline(rect.x_range(), rect.top() + 1.0, Stroke::new(2.0, theme::palette().keyword));
    }
    (rect, drawn.inner)
}

/// Tên các tab của một ô. Kéo tên tab để chuyển nó sang chỗ khác; nơi nhận đọc `TabId` từ egui.
fn tabs(ui: &mut egui::Ui, bench: &Session<FileStore>, pane: PaneId, can_click: bool) -> Option<Action> {
    let mut action = None;
    let shown = bench.tabs().shown_in(pane);
    let in_active = pane == bench.tabs().active_pane();
    ui.horizontal_wrapped(|ui| {
        for (index, tab) in bench.tabs().in_pane(pane) {
            let name = tab
                .editor()
                .path()
                .and_then(|path| path.file_name())
                .map_or_else(|| notice::untitled().to_string(), |name| name.to_string_lossy().into_owned());
            let modified = if tab.editor().document().is_modified() { " ●" } else { "" };
            let selected = shown == Some(index);
            let mut label = RichText::new(format!("{name}{modified}"));
            if selected && in_active {
                label = label.strong();
            }
            let response = ui.add(Button::selectable(selected, label).sense(Sense::click_and_drag()));
            if response.clicked() {
                action = Some(Action::Click(index));
            }
            if can_click && response.drag_started_by(PointerButton::Primary) {
                DragAndDrop::set_payload(ui.ctx(), tab.id());
            }
            // Tên tab đi theo chuột trong lúc kéo.
            if DragAndDrop::payload::<TabId>(ui.ctx()).is_some_and(|id| *id == tab.id())
                && let Some(at) = ui.input(|i| i.pointer.latest_pos())
            {
                let over = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::new("dragged-tab")));
                over.text(at + vec2(12.0, 12.0), Align2::LEFT_TOP, &name, theme::font(), theme::palette().ink);
            }
            if ui.small_button("×").clicked() {
                action = Some(Action::Close(index));
            }
            ui.add_space(10.0);
        }
    });
    action.filter(|_| can_click)
}

#[cfg(test)]
mod tests {
    use crate::testing::{App, text_at};
    use crate::window::domain::Input;

    #[test]
    fn clicking_a_tab_switches_to_it_and_gives_it_the_keys() {
        let mut app = App::file("tab-click", "a.md");
        app.open("b.md");
        app.draw(Vec::new());
        let at = text_at(&app.draw(Vec::new()), "a.md").unwrap();
        app.click(at + eframe::egui::vec2(3.0, 3.0));
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
        assert_eq!(app.focus(), "file_view");
    }

    #[test]
    fn the_tabs_stay_visible_behind_the_settings_page() {
        let mut app = App::file("tab-settings", "a.md");
        // Đường dẫn ở footer hiện tên file đang chọn, nên tìm tên của tab còn lại.
        app.open("b.md");
        app.draw(Vec::new());
        assert!(text_at(&app.draw(Vec::new()), "a.md").is_some());
        app.command("settings.open");
        app.draw(Vec::new());
        assert!(text_at(&app.draw(Vec::new()), "a.md").is_some(), "dải tab vẫn ở dưới hộp nổi");
    }

    #[test]
    fn opening_a_file_adds_a_tab_and_opening_it_again_switches_back() {
        let mut app = App::file("tab-open", "a.md");
        app.input(Input::Text("X".into()));
        app.open("b.md");
        assert_eq!(app.gui.bench.borrow().tabs().len(), 2);
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
        app.open("a.md");
        assert_eq!(app.gui.bench.borrow().tabs().len(), 2, "file đã mở thì không thêm tab");
        assert_eq!(app.text(), "Xalpha\n", "chuyển tab giữ nguyên nội dung đang sửa");
    }

    #[test]
    fn a_blank_place_is_not_a_tab_and_ctrl_alt_n_makes_one() {
        let mut app = App::folder("tab-blank");
        assert!(app.gui.bench.borrow().is_blank());
        app.draw(Vec::new());
        assert_eq!(app.text(), "", "chỗ trống không nhận chữ");
        app.press("ctrl+alt+n");
        assert!(!app.gui.bench.borrow().is_blank());
        assert_eq!(app.gui.bench.borrow().tabs().len(), 1);
        app.input(Input::Text("x".into()));
        assert_eq!(app.text(), "x");
    }

    #[test]
    fn closing_a_clean_tab_needs_no_question() {
        let mut app = App::file("tab-close", "a.md");
        app.open("b.md");
        app.command("tab.close");
        assert!(!app.visible("unsaved_dialog"));
        assert_eq!(app.gui.bench.borrow().tabs().len(), 1);
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
    }

    #[test]
    fn tab_keys_cycle_and_clear_the_find_box() {
        let mut app = App::file("tab-keys", "a.md");
        app.open("b.md");
        app.command("find.open");
        assert!(app.visible("find"));
        app.command("tab.next");
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
        assert!(!app.visible("find"), "ô tìm của tab cũ bị bỏ");
        app.command("tab.prev");
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
    }
}
