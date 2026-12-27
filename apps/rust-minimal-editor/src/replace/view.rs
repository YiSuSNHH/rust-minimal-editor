use crate::i18n::t;
use eframe::egui;
use editor::ReplaceState;

use crate::shared::Shared;
use crate::window::view::{prompt_panel, text_field};
use crate::window::domain::{Input, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "replace";

pub struct Replace {
    bench: Shared,
    state: Option<ReplaceState>,
}

impl Replace {
    pub fn new(bench: Shared) -> Self {
        Self { bench, state: None }
    }
}

impl Module for Replace {
    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        match name {
            "edit.replace" => {
                self.bench.borrow_mut().other_key();
                let open = self.state.is_some();
                Some(vec![if open { Request::Close(NAME.into()) } else { Request::Show(NAME.into()) }])
            }
            "edit.replaceAll" => {
                let mut bench = self.bench.borrow_mut();
                bench.other_key();
                if let Some(state) = &self.state
                    && let Some(notice) = editor::replace_all(bench.text_mut(), &state.find, &state.with)
                {
                    bench.notify(notice);
                }
                Some(Vec::new())
            }
            _ => None,
        }
    }

    fn accepts(&self, command: &str) -> bool {
        command == "edit.replace" || command == "edit.replaceAll"
    }

    fn activated(&mut self) {
        self.state = Some(ReplaceState::default());
    }

    fn dismissed(&mut self) {
        self.state = None;
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        let mut bench = self.bench.borrow_mut();
        bench.other_key();
        let Some(state) = self.state.as_mut() else {
            return Vec::new();
        };
        match input {
            Input::Escape => return vec![Request::Close(NAME.into())],
            Input::Tab => state.on_with = !state.on_with,
            Input::Enter => {
                if let Some(notice) = editor::replace_one(bench.text_mut(), &state.find, &state.with) {
                    bench.notify(notice);
                }
            }
            Input::Text(text) | Input::Paste(text) => {
                let field = if state.on_with { &mut state.with } else { &mut state.find };
                field.extend(text.chars().filter(|c| !c.is_control()));
            }
            Input::Backspace => {
                if state.on_with { &mut state.with } else { &mut state.find }.pop();
            }
            _ => {}
        }
        Vec::new()
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        if let Some(state) = &self.state {
            // Hai ô: chỉ ô đang được chọn nhận chữ đang soạn.
            let preedit = frame.preedit();
            let (find, with) = if state.on_with { ("", preedit) } else { (preedit, "") };
            prompt_panel(ui, "prompt", |ui| {
                text_field(ui, t("replace.find_label"), &state.find, find);
                text_field(ui, t("replace.replace_label"), &state.with, with);
            });
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use editor::Notice;

    use super::*;
    use crate::testing::{App, text_at};
    use crate::window::handler::Sink;

    fn fields(app: &mut App, find: &str, with: &str) {
        app.command("edit.replace");
        app.input(Input::Text(find.into()));
        app.input(Input::Tab);
        app.input(Input::Text(with.into()));
        app.input(Input::Tab);
    }

    #[test]
    fn replace_one_changes_the_next_hit_each_time_enter_is_pressed() {
        let mut app = App::file("replace-one", "a.md");
        fields(&mut app, "a", "Q");
        app.input(Input::Enter);
        assert_eq!(app.text(), "Qlpha\n");
        app.input(Input::Enter);
        assert_eq!(app.text(), "QlphQ\n");
        assert!(app.visible(NAME), "hộp vẫn mở để thay tiếp");
    }

    #[test]
    fn replace_all_is_one_undo_step_and_reports_the_count() {
        let mut app = App::file("replace-all", "a.md");
        fields(&mut app, "a", "o");
        app.command("edit.replaceAll");
        assert_eq!(app.text(), "olpho\n");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(Notice::Replaced { count: 2 })));
        app.input(Input::Escape);
        app.command("edit.undo");
        assert_eq!(app.text(), "alpha\n", "một lần Ctrl+Z trả lại cả hai chỗ");
    }

    #[test]
    fn replace_without_a_hit_says_so_and_changes_nothing() {
        let mut app = App::file("replace-miss", "a.md");
        fields(&mut app, "zz", "Q");
        app.input(Input::Enter);
        app.command("edit.replaceAll");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(Notice::NoMatch { .. })));
        assert_eq!(app.text(), "alpha\n");
        assert!(!app.gui.bench.borrow().editor().document().is_modified());
    }

    #[test]
    fn replace_all_does_nothing_without_the_box() {
        let mut app = App::file("replace-closed", "a.md");
        app.command("edit.replaceAll");
        assert_eq!(app.text(), "alpha\n");
        assert!(!app.visible(NAME));
    }

    #[test]
    fn composed_text_is_drawn_in_the_selected_field_only() {
        let mut app = App::file("replace-ime", "a.md");
        app.command("edit.replace");
        app.input(Input::Tab);
        app.gui.shell.preedit_mut().push_str("vie");
        let output = app.draw(Vec::new());
        assert!(text_at(&output, "Thay bằng: vie").is_some());
        assert!(text_at(&output, "Tìm: ").is_some());
    }
}
