use crate::i18n::{t, tf};
use std::path::PathBuf;

use eframe::egui::{self, Frame as Fill, Label, RichText};

use super::engine;
use crate::shared::{self, Shared};
use crate::window::view::prompt_panel;
use crate::theme;
use crate::window::domain::{Input, Motion, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "recent_folders";

pub struct RecentFolders {
    bench: Shared,
    /// Mới nhất đứng đầu, thư mục đang mở luôn ở vị trí 0.
    folders: Vec<PathBuf>,
    /// Thư mục trạng thái và danh sách đã ghi lần cuối, để chỉ ghi khi có thay đổi.
    state_dir: Option<PathBuf>,
    saved: Vec<PathBuf>,
    /// Dòng đang chọn khi hộp đang mở.
    selected: Option<usize>,
}

impl RecentFolders {
    pub fn new(bench: Shared, state_dir: Option<PathBuf>, saved: Vec<PathBuf>) -> Self {
        let folders = editor::restore_folders(saved.clone(), bench.borrow().root());
        let mut module = Self { bench, folders, state_dir, saved, selected: None };
        module.persist();
        module
    }

    fn persist(&mut self) {
        if self.folders == self.saved {
            return;
        }
        if let Some(dir) = &self.state_dir
            && let Err(error) = engine::save(dir, &self.folders)
        {
            self.bench.borrow_mut().report(tf("recent_folders.save_failed", &[&error.to_string()]));
        }
        self.saved = self.folders.clone();
    }

    /// Đổi sang thư mục đã chọn. Còn tab chưa lưu thì bị từ chối, hộp vẫn đóng.
    fn choose(&mut self, at: usize) -> Vec<Request> {
        if let Some(folder) = self.folders.get(at).cloned() {
            self.bench.borrow_mut().open_folder(folder.clone());
            if self.bench.borrow().root() == folder {
                editor::remember_folder(&mut self.folders, &folder);
                self.persist();
            }
        }
        let mut requests = vec![Request::Close(NAME.into())];
        requests.extend(shared::follow_up(&self.bench));
        requests
    }
}

impl Module for RecentFolders {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        (name == "folder.recent").then(|| {
            self.bench.borrow_mut().other_key();
            let open = self.selected.is_some();
            vec![if open { Request::Close(NAME.into()) } else { Request::Show(NAME.into()) }]
        })
    }

    fn accepts(&self, command: &str) -> bool {
        command == "folder.recent"
    }

    fn activated(&mut self) {
        self.selected = Some(0);
    }

    fn dismissed(&mut self) {
        self.selected = None;
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        self.bench.borrow_mut().other_key();
        let Some(selected) = self.selected else {
            return Vec::new();
        };
        match input {
            Input::Escape => return vec![Request::Close(NAME.into())],
            Input::Enter => return self.choose(selected),
            Input::Move { motion: Motion::Up, .. } => self.selected = Some(selected.saturating_sub(1)),
            Input::Move { motion: Motion::Down, .. } => {
                self.selected = Some((selected + 1).min(self.folders.len().saturating_sub(1)));
            }
            _ => {}
        }
        Vec::new()
    }

    fn view(&mut self, ui: &mut egui::Ui, _frame: &mut dyn Frame) -> Vec<Request> {
        if let Some(selected) = self.selected {
            prompt_panel(ui, "recent_folders", |ui| {
                if self.folders.is_empty() {
                    ui.add(Label::new(t("recent_folders.empty")).selectable(false));
                }
                for (at, folder) in self.folders.iter().enumerate() {
                    let fill = if at == selected { theme::palette().selected_row } else { theme::palette().background };
                    Fill::new().fill(fill).show(ui, |ui| {
                        ui.add(Label::new(RichText::new(folder.display().to_string())).selectable(false).truncate());
                    });
                }
            });
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use editor::Notice;

    use super::*;
    use crate::testing::App;

    fn folders(app: &App) -> &[PathBuf] {
        &app.module::<RecentFolders>(NAME).folders
    }

    #[test]
    fn alt_r_switches_to_a_recent_folder_and_keeps_the_newest_first() {
        let mut app = App::with_recent("recent", true);
        let (first, other) = (app.dir.clone(), app.other_folder());
        assert_eq!(folders(&app), [first.clone(), other.clone()]);
        app.command("folder.recent");
        assert_eq!(app.module::<RecentFolders>(NAME).selected, Some(0));
        app.input(Input::Move { motion: Motion::Down, extend: false });
        app.input(Input::Enter);
        assert!(!app.visible(NAME));
        assert_eq!(app.gui.bench.borrow().root(), other);
        assert_eq!(folders(&app), [other, first]);
        assert!(app.visible("explorer"));
    }

    #[test]
    fn changing_folder_is_refused_while_a_tab_has_unsaved_text() {
        let mut app = App::with_recent("recent-dirty", false);
        let first = app.dir.clone();
        app.open("a.md");
        app.input(Input::Text("X".into()));
        app.command("folder.recent");
        app.input(Input::Move { motion: Motion::Down, extend: false });
        app.input(Input::Enter);
        assert!(matches!(app.gui.bench.borrow().notice(), Some(Notice::FolderBlocked)));
        assert_eq!(app.gui.bench.borrow().root(), first);
        assert_eq!(app.text(), "Xalpha\n");
    }
}
