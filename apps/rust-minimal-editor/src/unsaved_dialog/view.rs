use crate::i18n::{t, tf};
use eframe::egui::{self, Label};
use editor::{Choice, Overlay, Session};

use crate::document::engine::FileStore;
use crate::shared::{Shared, follow_up};
use crate::notice;
use crate::window::domain::{Input, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "unsaved_dialog";

pub struct UnsavedDialog {
    pub bench: Shared,
}

impl UnsavedDialog {
    /// Trả lời xong mà không còn gì để hỏi thì đóng hộp.
    fn after(&self) -> Vec<Request> {
        let mut requests = follow_up(&self.bench);
        if !matches!(self.bench.borrow().overlay(), Overlay::Unsaved(_)) {
            requests.push(Request::Close(NAME.into()));
        }
        requests
    }
}

impl Module for UnsavedDialog {
    /// `app.quit` thuộc module này: còn thay đổi thì nó hỏi.
    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        (name == "app.quit").then(|| {
            self.bench.borrow_mut().request_quit();
            follow_up(&self.bench)
        })
    }

    fn accepts(&self, _command: &str) -> bool {
        false
    }

    fn modal(&self) -> bool {
        true
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        if *input != Input::Escape {
            return Vec::new();
        }
        self.bench.borrow_mut().dismiss_question();
        self.after()
    }

    fn view(&mut self, ui: &mut egui::Ui, _frame: &mut dyn Frame) -> Vec<Request> {
        let ctx = ui.ctx().clone();
        let chosen = dialog(&ctx, &mut self.bench.borrow_mut());
        if chosen { self.after() } else { Vec::new() }
    }
}

/// Trả `true` khi người dùng vừa bấm một nút.
fn dialog(ctx: &egui::Context, bench: &mut Session<FileStore>) -> bool {
    if !matches!(bench.overlay(), Overlay::Unsaved(_)) {
        return false;
    }
    let name = bench.file_name().unwrap_or_else(|| notice::untitled().into());
    let mut choice = None;
    egui::Modal::new(egui::Id::new("unsaved")).show(ctx, |ui| {
        ui.add(Label::new(tf("unsaved_dialog.has_changes", &[&name])).selectable(false));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (label, value) in [(t("unsaved_dialog.save"), Choice::Save), (t("unsaved_dialog.discard"), Choice::Discard), (t("unsaved_dialog.cancel"), Choice::Cancel)] {
                if ui.button(label).clicked() {
                    choice = Some(value);
                }
            }
        });
    });
    if let Some(choice) = choice {
        bench.choose(choice);
        ctx.request_repaint();
    }
    choice.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{App, text_at};

    fn changed(tag: &str) -> App {
        let mut app = App::file(tag, "a.md");
        app.input(Input::Text("X".into()));
        app
    }

    /// Bấm một nút của hộp.
    fn press(app: &mut App, label: &str) {
        app.draw(Vec::new());
        let at = text_at(&app.draw(Vec::new()), label).expect(label);
        app.click(at + egui::vec2(3.0, 3.0));
    }

    #[test]
    fn unsaved_dialog_cancel_discard_and_save() {
        let mut app = changed("dialog-cancel");
        app.command("tab.close");
        assert!(app.visible(NAME));
        app.command("tab.next");
        assert!(app.visible(NAME), "lệnh khác bị từ chối");
        press(&mut app, "Hủy");
        assert!(!app.visible(NAME));
        assert_eq!(app.text(), "Xalpha\n");

        let mut app = changed("dialog-discard");
        app.command("tab.close");
        press(&mut app, "Bỏ thay đổi");
        assert_eq!(app.gui.bench.borrow().tabs().len(), 1);
        assert_eq!(app.path(), None, "tab cuối cùng đóng thì còn buffer trống");
        assert_eq!(std::fs::read_to_string(app.dir.join("a.md")).unwrap(), "alpha\n");

        let mut app = changed("dialog-save");
        app.command("tab.close");
        press(&mut app, "Lưu");
        assert!(!app.visible(NAME));
        assert_eq!(app.path(), None);
        assert_eq!(std::fs::read_to_string(app.dir.join("a.md")).unwrap(), "Xalpha\n");
    }

    #[test]
    fn quit_asks_about_each_changed_tab_in_turn() {
        let mut app = changed("dialog-quit");
        app.open("b.md");
        app.input(Input::Text("Y".into()));
        app.command("app.quit");
        assert_eq!(app.path(), Some(app.dir.join("a.md")), "tab đầu tiên bị đổi được chọn");
        press(&mut app, "Bỏ thay đổi");
        assert!(app.visible(NAME), "còn một tab nữa");
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
        assert!(!app.gui.bench.borrow().should_quit());
        press(&mut app, "Bỏ thay đổi");
        assert!(app.gui.bench.borrow().should_quit());
    }

    #[test]
    fn escape_cancels_the_question() {
        let mut app = changed("dialog-escape");
        app.command("app.quit");
        app.input(Input::Escape);
        assert!(!app.visible(NAME));
        assert!(!app.gui.bench.borrow().should_quit());
        assert_eq!(app.focus(), "file_view");
    }

    #[test]
    fn quit_asks_only_when_modified() {
        let mut app = App::file("quit-clean", "a.md");
        app.command("app.quit");
        assert!(app.gui.bench.borrow().should_quit());

        let mut app = changed("quit-dirty");
        app.command("app.quit");
        assert!(!app.gui.bench.borrow().should_quit());
        app.command("file.save");
        assert!(app.visible(NAME), "hộp chặn lệnh khác");
    }

    #[test]
    fn failed_or_conflicting_save_keeps_the_tab_open() {
        let mut app = changed("dialog-conflict");
        app.command("tab.close");
        std::fs::write(app.dir.join("a.md"), "outside\n").unwrap();
        press(&mut app, "Lưu");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(editor::Notice::Conflict)));
        assert_eq!(app.text(), "Xalpha\n");

        let mut app = changed("dialog-failed");
        app.command("tab.close");
        app.move_folder_away();
        press(&mut app, "Lưu");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(editor::Notice::SaveFailed(_) | editor::Notice::Conflict)));
        assert_eq!(app.text(), "Xalpha\n", "lưu lỗi thì không đóng tab");
        assert_eq!(app.gui.bench.borrow().tabs().len(), 1);
    }
}
