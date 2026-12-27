use crate::i18n::t;
use eframe::egui;

use crate::shared::{self, Shared};
use crate::window::view::{prompt_panel, text_field};
use crate::window::domain::{Input, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "save_as";

pub struct SaveAs {
    bench: Shared,
    /// Tên đang gõ, khi hộp đang mở.
    name: Option<String>,
}

impl SaveAs {
    pub fn new(bench: Shared) -> Self {
        Self { bench, name: None }
    }
}

impl Module for SaveAs {
    fn accepts(&self, _command: &str) -> bool {
        false
    }

    fn modal(&self) -> bool {
        true
    }

    fn activated(&mut self) {
        self.name = Some(String::new());
    }

    /// Bị đóng khi chưa đặt tên xong thì việc đang chờ cũng bỏ.
    fn dismissed(&mut self) {
        if self.name.take().is_some() {
            self.bench.borrow_mut().forget_save_as();
        }
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        let Some(name) = self.name.as_mut() else {
            return Vec::new();
        };
        if *input == Input::Enter {
            // Không gọi `other_key`: Enter lần hai với tên trùng phải còn biết lần trước đã cảnh báo.
            if !self.bench.borrow_mut().save_as(name) {
                return Vec::new();
            }
            self.name = None;
            let mut requests = vec![Request::Close(NAME.into())];
            requests.extend(shared::follow_up(&self.bench));
            return requests;
        }
        self.bench.borrow_mut().other_key();
        match input {
            Input::Escape => return vec![Request::Close(NAME.into())],
            Input::Text(text) | Input::Paste(text) => name.extend(text.chars().filter(|c| !c.is_control())),
            Input::Backspace => {
                name.pop();
            }
            _ => {}
        }
        Vec::new()
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        if let Some(name) = &self.name {
            prompt_panel(ui, "prompt", |ui| text_field(ui, t("save_as.label"), name, frame.preedit()));
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use editor::Choice;

    use super::*;
    use crate::testing::{App, text_at};
    use crate::window::handler::Sink;

    /// Buffer chưa có tên đã gõ `hi`, người dùng thoát và chọn "Lưu".
    fn quit_then_save(tag: &str) -> App {
        let mut app = App::folder(tag);
        // Chỗ trống không nhận chữ: phải có tab Untitled trước.
        app.command("file.untitled");
        app.command("view.explorer");
        app.input(Input::Text("hi".into()));
        app.command("app.quit");
        app.gui.bench.borrow_mut().choose(Choice::Save);
        app.draw(Vec::new());
        assert!(app.visible(NAME));
        app
    }

    #[test]
    fn untitled_save_asks_name_under_root_then_quits() {
        let mut app = quit_then_save("untitled");
        app.input(Input::Text("a.md".into()));
        app.input(Input::Enter);
        let file = app.dir.join("a.md");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "alpha\n", "existing file needs confirmation");
        app.input(Input::Enter);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hi");
        assert!(app.gui.bench.borrow().should_quit());
    }

    #[test]
    fn escape_drops_the_pending_quit_and_clicks_cannot_close_the_box() {
        let mut app = quit_then_save("untitled-escape");
        app.command("view.search");
        assert!(app.visible(NAME), "lệnh khác bị từ chối");
        app.input(Input::Escape);
        assert!(!app.visible(NAME));
        assert!(!app.gui.bench.borrow().should_quit());
        assert!(!app.gui.bench.borrow().modal(), "không còn việc nào chờ tên");
    }

    #[test]
    fn composed_text_is_drawn_in_the_save_as_box() {
        let mut app = App::folder("save-as-ime");
        app.command("file.untitled");
        app.command("view.explorer");
        app.command("file.save");
        app.gui.shell.preedit_mut().push_str("vie");
        assert!(text_at(&app.draw(Vec::new()), "Lưu thành: vie").is_some());
    }
}
