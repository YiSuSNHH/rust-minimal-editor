use crate::i18n::t;
use std::path::{Path, PathBuf};

use eframe::egui;

use crate::shared::{self, Shared};
use crate::window::domain::{Input, Request};
use crate::window::engine::{Frame, Module};
use crate::window::view::{prompt_panel, text_field};

pub const NAME: &str = "open_folder";

pub struct OpenFolder {
    bench: Shared,
    /// Chữ đang gõ khi hộp đang mở.
    query: Option<String>,
}

impl OpenFolder {
    pub fn new(bench: Shared) -> Self {
        Self { bench, query: None }
    }
}

/// Đổi đường dẫn người dùng gõ thành đường dẫn đầy đủ. Đường dẫn tương đối tính từ `root`,
/// `~` là thư mục nhà. Chuỗi rỗng thì không có gì.
pub fn resolve(text: &str, root: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let path = match (text.strip_prefix("~/"), text == "~", home) {
        (Some(rest), _, Some(home)) => home.join(rest),
        (_, true, Some(home)) => home.to_path_buf(),
        _ => PathBuf::from(text),
    };
    Some(if path.is_absolute() { path } else { root.join(path) })
}

impl Module for OpenFolder {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        (name == "folder.open").then(|| {
            self.bench.borrow_mut().other_key();
            let open = self.query.is_some();
            vec![if open { Request::Close(NAME.into()) } else { Request::Show(NAME.into()) }]
        })
    }

    fn accepts(&self, command: &str) -> bool {
        command == "folder.open"
    }

    fn activated(&mut self) {
        self.query = Some(String::new());
    }

    fn dismissed(&mut self) {
        self.query = None;
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        self.bench.borrow_mut().other_key();
        let Some(query) = self.query.as_mut() else {
            return Vec::new();
        };
        match input {
            Input::Escape => vec![Request::Close(NAME.into())],
            Input::Enter => {
                let root = self.bench.borrow().root().to_path_buf();
                let home = std::env::var_os("HOME").map(PathBuf::from);
                let folder = resolve(query, &root, home.as_deref())
                    .and_then(|path| path.canonicalize().ok())
                    .filter(|path| path.is_dir());
                let Some(folder) = folder else {
                    self.bench.borrow_mut().report(t("open_folder.not_found"));
                    return Vec::new();
                };
                self.bench.borrow_mut().open_folder(folder);
                let mut requests = vec![Request::Close(NAME.into())];
                requests.extend(shared::follow_up(&self.bench));
                requests
            }
            Input::Text(text) | Input::Paste(text) => {
                query.push_str(text);
                Vec::new()
            }
            Input::Backspace => {
                query.pop();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        if let Some(query) = &self.query {
            prompt_panel(ui, "open_folder", |ui| {
                text_field(ui, t("open_folder.label"), query, frame.preedit());
            });
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::App;

    #[test]
    fn a_path_is_relative_to_the_folder_unless_absolute_and_tilde_means_home() {
        let root = Path::new("/work/proj");
        let home = Path::new("/work/u");
        assert_eq!(resolve("  ", root, Some(home)), None);
        assert_eq!(resolve("src", root, Some(home)), Some(PathBuf::from("/work/proj/src")));
        assert_eq!(resolve("/etc", root, Some(home)), Some(PathBuf::from("/etc")));
        assert_eq!(resolve("~/docs", root, Some(home)), Some(PathBuf::from("/work/u/docs")));
        assert_eq!(resolve("~", root, Some(home)), Some(PathBuf::from("/work/u")));
    }

    #[test]
    fn ctrl_o_types_a_folder_and_enter_switches_to_it() {
        let mut app = App::folder("open-folder");
        let other = app.other_folder();
        std::fs::create_dir_all(&other).unwrap();
        app.press("ctrl+o");
        assert!(app.visible(NAME));
        app.input(Input::Text(other.display().to_string()));
        app.input(Input::Enter);
        assert!(!app.visible(NAME));
        assert_eq!(app.gui.bench.borrow().root(), other);
    }

    #[test]
    fn a_missing_folder_keeps_the_box_open_and_says_so() {
        let mut app = App::folder("open-folder-missing");
        let before = app.gui.bench.borrow().root().to_path_buf();
        app.press("ctrl+o");
        app.input(Input::Text("khong-co-thu-muc-nay".into()));
        app.input(Input::Enter);
        assert!(app.visible(NAME));
        assert_eq!(app.gui.bench.borrow().root(), before);
        assert!(app.message().contains(t("open_folder.not_found")), "{}", app.message());
    }

    #[test]
    fn unsaved_text_blocks_the_switch() {
        let mut app = App::file("open-folder-dirty", "a.md");
        let before = app.gui.bench.borrow().root().to_path_buf();
        let other = app.other_folder();
        std::fs::create_dir_all(&other).unwrap();
        app.input(Input::Text("x".into()));
        app.press("ctrl+o");
        app.input(Input::Text(other.display().to_string()));
        app.input(Input::Enter);
        assert_eq!(app.gui.bench.borrow().root(), before, "chữ chưa lưu nên không đổi thư mục");
    }
}
