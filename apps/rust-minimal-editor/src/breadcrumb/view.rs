use crate::i18n::t;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Button, Popup, PopupCloseBehavior, RectAlign, RichText, ScrollArea};
use editor::{DirectoryReader, Entry, Notice};

use crate::shared::{Shared, follow_up};
use crate::window::domain::Request;
use crate::window::engine::{Frame, Module};
use crate::{notice, theme};

/// Chiều cao tối đa của danh sách.
const HEIGHT: f32 = 320.0;

/// Danh sách đang sổ ra. Đọc một lần lúc bấm, và khi đi vào folder khác.
struct Listing {
    /// Folder lúc vừa sổ, để biết khi nào có đường quay lại.
    start: PathBuf,
    dir: PathBuf,
    entries: Vec<Entry>,
}

pub struct Breadcrumb {
    bench: Shared,
    listing: Option<Listing>,
}

impl Breadcrumb {
    pub fn new(bench: Shared) -> Self {
        Self { bench, listing: None }
    }

    /// Đọc một folder vào danh sách. Lỗi thì báo và giữ danh sách cũ.
    fn list(&mut self, start: PathBuf, dir: PathBuf) {
        let mut bench = self.bench.borrow_mut();
        match bench.store().read_dir(&dir) {
            Ok(mut entries) => {
                editor::arrange_entries(&mut entries);
                self.listing = Some(Listing { start, dir, entries });
            }
            Err(error) => bench.notify(Notice::ReadDirFailed(error)),
        }
    }

    /// Nội dung danh sách. Trả file vừa được chọn.
    fn popup(&mut self, ui: &mut egui::Ui, current: Option<&Path>) -> Option<PathBuf> {
        let listing = self.listing.as_ref()?;
        let mut enter = None;
        let mut picked = None;
        ui.set_min_width(220.0);
        ui.label(RichText::new(listing.dir.display().to_string()).small().color(theme::palette().comment));
        ScrollArea::vertical().max_height(HEIGHT).show(ui, |ui| {
            if listing.dir != listing.start && ui.selectable_label(false, "‹ ..").clicked() {
                enter = listing.dir.parent().map(Path::to_path_buf);
            }
            if listing.entries.is_empty() {
                ui.label(t("breadcrumb.empty"));
            }
            for entry in &listing.entries {
                let path = listing.dir.join(&entry.name);
                // Folder chứa file đang mở cũng được tô.
                let on_path = current.is_some_and(|current| current.starts_with(&path));
                let label = if entry.is_dir { format!("▸ {}", entry.name) } else { format!("  {}", entry.name) };
                if ui.selectable_label(on_path, label).clicked() {
                    if entry.is_dir { enter = Some(path) } else { picked = Some(path) }
                }
            }
        });
        if let Some(dir) = enter {
            let start = listing.start.clone();
            self.list(start, dir);
        }
        picked
    }
}

/// Các đoạn đường dẫn, mỗi đoạn kèm folder chứa những mục cùng cấp với nó.
/// Đoạn đầu là thư mục gốc: sổ ra nội dung của chính nó.
fn crumbs(root: &Path, file: Option<&Path>, blank: bool) -> Vec<(String, PathBuf)> {
    let Some(file) = file else {
        // Chỗ trống hiện thư mục đang mở. Tab Untitled thì hiện tên Untitled.
        let name = if blank {
            root.file_name().unwrap_or(root.as_os_str()).to_string_lossy().into_owned()
        } else {
            notice::untitled().into()
        };
        return vec![(name, root.to_path_buf())];
    };
    let parts = editor::breadcrumb_parts(root, file);
    let count = parts.len();
    let level = |index: usize| match index {
        0 => root.to_path_buf(),
        _ => file.ancestors().nth(count - index).unwrap_or(root).to_path_buf(),
    };
    parts.into_iter().enumerate().map(|(index, part)| (part, level(index))).collect()
}

impl Module for Breadcrumb {
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let (crumbs, current, modified) = {
            let bench = self.bench.borrow();
            let path = bench.editor().path();
            let crumbs = crumbs(bench.root(), path, bench.is_blank());
            (crumbs, path.map(Path::to_path_buf), bench.editor().document().is_modified())
        };
        let mut picked = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding.x = 2.0;
            for (index, (part, dir)) in crumbs.into_iter().enumerate() {
                if index > 0 {
                    ui.label(" › ");
                }
                let response = ui.add_enabled(frame.can_click(), Button::new(part).frame_when_inactive(false));
                if response.clicked() {
                    self.bench.borrow_mut().other_key();
                    self.list(dir.clone(), dir);
                }
                Popup::menu(&response)
                    .align(RectAlign::TOP_START)
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        if let Some(path) = self.popup(ui, current.as_deref()) {
                            picked = Some(path);
                            ui.close();
                        }
                    });
            }
            if modified {
                ui.label(" ●");
            }
        });
        let Some(path) = picked else {
            return Vec::new();
        };
        self.bench.borrow_mut().open_path(path);
        follow_up(&self.bench)
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::vec2;

    use super::*;
    use crate::testing::{App, text_at};

    fn click(app: &mut App, label: &str) {
        app.draw(Vec::new());
        let at = text_at(&app.draw(Vec::new()), label).unwrap_or_else(|| panic!("không thấy {label:?}"));
        app.click(at + vec2(3.0, 3.0));
    }

    #[test]
    fn breadcrumb_starts_at_the_root_folder_and_ends_at_the_file() {
        let names = |file: Option<&str>| -> Vec<(String, PathBuf)> { crumbs(Path::new("/w/p"), file.map(Path::new), false) };
        assert_eq!(crumbs(Path::new("/w/p"), None, true), [("p".to_string(), PathBuf::from("/w/p"))]);
        assert_eq!(crumbs(Path::new("/w/p"), None, false), [(notice::untitled().to_string(), PathBuf::from("/w/p"))]);
        assert_eq!(
            names(Some("/w/p/docs/b.md")),
            [
                ("p".to_string(), PathBuf::from("/w/p")),
                ("docs".to_string(), PathBuf::from("/w/p")),
                ("b.md".to_string(), PathBuf::from("/w/p/docs")),
            ]
        );
        let outside = names(Some("/x/y.md"));
        assert_eq!(outside.last(), Some(&("y.md".to_string(), PathBuf::from("/x"))));
    }

    #[test]
    fn clicking_the_file_name_lists_its_siblings_and_opens_one() {
        let mut app = App::file("crumb-open", "a.md");
        std::fs::create_dir_all(app.dir.join("sub")).unwrap();
        std::fs::write(app.dir.join("sub/deep.md"), "deep\n").unwrap();
        // Tên file có cả trên tab (vẽ sau), nên bấm vào đoạn gốc để sổ cùng danh sách.
        click(&mut app, "p");
        click(&mut app, "▸ sub");
        click(&mut app, "  deep.md");
        assert_eq!(app.path(), Some(app.dir.join("sub/deep.md")));
        assert_eq!(app.text(), "deep\n");
        app.draw(Vec::new());
        assert!(text_at(&app.draw(Vec::new()), "  deep.md").is_none(), "chọn xong thì danh sách đóng");
    }

    #[test]
    fn the_list_can_go_back_up_to_where_it_started() {
        let mut app = App::file("crumb-up", "a.md");
        std::fs::create_dir_all(app.dir.join("sub")).unwrap();
        click(&mut app, "p");
        click(&mut app, "▸ sub");
        click(&mut app, "‹ ..");
        click(&mut app, "  b.md");
        assert_eq!(app.text(), "beta\n");
    }
}
