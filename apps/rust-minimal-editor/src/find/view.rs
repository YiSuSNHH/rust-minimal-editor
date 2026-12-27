use crate::i18n::t;
use eframe::egui;
use editor::{FindState, SearchOptions};

use crate::shared::Shared;
use crate::window::view::{prompt_panel, text_field};
use crate::window::domain::{Input, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "find";

pub struct Find {
    bench: Shared,
    state: Option<FindState>,
}

impl Find {
    pub fn new(bench: Shared) -> Self {
        Self { bench, state: None }
    }
}

impl Module for Find {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        if name == "find.select_all" {
            // Alt+Enter: chọn mọi kết quả thành nhiều con trỏ, rồi đóng ô tìm (ADR 0024).
            let state = self.state.as_ref()?;
            let (query, options) = (state.query.clone(), state.options);
            let mut bench = self.bench.borrow_mut();
            if let Some(notice) = editor::find_select_all(bench.text_mut(), &query, options) {
                bench.notify(notice);
            }
            drop(bench);
            self.state = None;
            return Some(vec![Request::Close(NAME.into()), Request::Focus(crate::file_view::NAME.into())]);
        }
        (name == "find.open").then(|| {
            self.bench.borrow_mut().other_key();
            // Con trỏ phải thấy được trong văn bản, nên phím "focus" về đó.
            vec![Request::Focus(crate::file_view::NAME.into()), Request::Show(NAME.into())]
        })
    }

    /// Mở lại ô thì tìm từ vị trí con trỏ lúc này.
    fn activated(&mut self) {
        let mut bench = self.bench.borrow_mut();
        bench.set_highlight("", SearchOptions::default());
        self.state = Some(FindState::new(bench.editor().document().cursor()));
    }

    fn dismissed(&mut self) {
        self.state = None;
        self.bench.borrow_mut().set_highlight("", SearchOptions::default());
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        let mut bench = self.bench.borrow_mut();
        bench.other_key();
        let Some(state) = self.state.as_mut() else {
            return Vec::new();
        };
        let found = match input {
            Input::Escape => return vec![Request::Close(NAME.into())],
            Input::Enter => {
                let cursor = bench.editor().document().cursor();
                editor::find_jump(bench.text_mut(), &state.query, state.options, cursor, true)
            }
            Input::Backspace => {
                state.query.pop();
                editor::find_jump(bench.text_mut(), &state.query, state.options, state.anchor(), false)
            }
            Input::Text(text) | Input::Paste(text) => {
                state.query.extend(text.chars().filter(|c| !c.is_control()));
                editor::find_jump(bench.text_mut(), &state.query, state.options, state.anchor(), false)
            }
            _ => None,
        };
        if let Some(notice) = found {
            bench.notify(notice);
        }
        bench.set_highlight(&state.query, state.options);
        Vec::new()
    }

    /// Ô nhập, và ba công tắc bên dưới giống tìm trong thư mục: `Aa`, `ab`, `.*`. Bấm công tắc thì tìm lại từ chỗ mở ô.
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let mut toggled = None;
        if let Some(state) = &self.state {
            prompt_panel(ui, "prompt", |ui| {
                text_field(ui, t("find.find_label"), &state.query, frame.preedit());
                ui.horizontal(|ui| {
                    let toggles = [
                        ("Aa", state.options.case_sensitive, t("folder_search.toggle_case")),
                        ("ab", state.options.whole_word, t("folder_search.toggle_word")),
                        (".*", state.options.regex, t("folder_search.toggle_regex")),
                    ];
                    for (index, (label, on, hint)) in toggles.into_iter().enumerate() {
                        if ui.selectable_label(on, label).on_hover_text(hint).clicked() {
                            toggled = Some(index);
                        }
                    }
                });
            });
        }
        if let Some(index) = toggled {
            self.toggle(index);
        }
        Vec::new()
    }
}

impl Find {
    /// Đổi một công tắc rồi tìm lại từ chỗ mở ô.
    fn toggle(&mut self, index: usize) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let options = &mut state.options;
        match index {
            0 => options.case_sensitive = !options.case_sensitive,
            1 => options.whole_word = !options.whole_word,
            _ => options.regex = !options.regex,
        }
        let mut bench = self.bench.borrow_mut();
        if let Some(notice) = editor::find_jump(bench.text_mut(), &state.query, state.options, state.anchor(), false) {
            bench.notify(notice);
        }
        bench.set_highlight(&state.query, state.options);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{App, text_at};
    use crate::window::handler::Sink;
    use editor::Pos;
    use eframe::egui::vec2;

    #[test]
    fn the_find_box_has_three_options_and_a_toggle_searches_again() {
        let mut app = App::file("find-options", "a.md");
        app.press("ctrl+f");
        app.input(Input::Text("ALPHA".into()));
        assert!(!app.module::<Find>(NAME).state.as_ref().unwrap().options.case_sensitive);
        app.draw(Vec::new());
        let case = text_at(&app.draw(Vec::new()), "Aa").unwrap();
        app.click(case + vec2(3.0, 3.0));
        assert!(app.module::<Find>(NAME).state.as_ref().unwrap().options.case_sensitive);
        assert_eq!(app.gui.bench.borrow().editor().document().cursor(), Pos { line: 0, col: 0 }, "không còn chữ hoa khớp");
        let regex = text_at(&app.draw(Vec::new()), ".*").unwrap();
        app.click(regex + vec2(3.0, 3.0));
        app.input(Input::Text("(".into()));
        assert!(!app.message().is_empty(), "regex sai phải báo");
    }

    #[test]
    fn find_cut_and_undo_commands() {
        let mut app = App::file("find", "a.md");
        app.command("find.open");
        app.input(Input::Text("ph".into()));
        assert_eq!(app.gui.bench.borrow().editor().document().cursor().col, 2);
        app.input(Input::Escape);
        assert!(!app.visible(NAME));
        app.command("edit.selectAll");
        let left = app.command("edit.cut");
        assert!(left.contains(&Request::Copy("alpha".into())), "{left:?}");
        app.command("edit.undo");
        assert_eq!(app.text(), "alpha\n");
    }

    #[test]
    fn switching_tabs_closes_the_box() {
        let mut app = App::file("find-tabs", "a.md");
        app.open("b.md");
        app.command("find.open");
        app.command("tab.next");
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
        assert!(!app.visible(NAME), "ô tìm của tab cũ bị bỏ");
        app.command("tab.prev");
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
    }

    #[test]
    fn quitting_with_unsaved_text_closes_the_box_for_the_dialog() {
        let mut app = App::file("find-quit", "a.md");
        app.input(Input::Text("X".into()));
        app.command("find.open");
        app.command("app.quit");
        assert!(!app.visible(NAME));
        assert!(matches!(app.gui.bench.borrow().overlay(), editor::Overlay::Unsaved(_)));
        app.input(Input::Escape);
        assert!(!app.gui.bench.borrow().should_quit());
    }

    #[test]
    fn composed_text_is_drawn_in_the_find_box_only() {
        let mut app = App::file("find-ime", "a.md");
        app.command("find.open");
        app.gui.shell.preedit_mut().push_str("vie");
        assert!(text_at(&app.draw(Vec::new()), "Tìm: vie").is_some());
        assert_eq!(app.text(), "alpha\n");
    }

    #[test]
    fn alt_enter_past_the_limit_warns_with_both_numbers() {
        let mut app = App::file("find-limit", "a.md");
        app.input(Input::Paste("zq\n".repeat(501)));
        app.press("ctrl+f");
        app.input(Input::Text("zq".into()));
        app.press("alt+enter");
        assert!(app.message().contains("500") && app.message().contains("501"), "{}", app.message());
    }

    #[test]
    fn alt_enter_selects_every_match_and_typing_changes_them_all() {
        let mut app = App::file("find-select-all", "a.md");
        app.press("ctrl+f");
        app.input(Input::Text("a".into()));
        app.press("alt+enter");
        assert!(app.module::<Find>(NAME).state.is_none(), "ô tìm đóng sau khi chọn");
        app.input(Input::Text("Z".into()));
        assert_eq!(app.text(), "ZlphZ\n");
    }
}
