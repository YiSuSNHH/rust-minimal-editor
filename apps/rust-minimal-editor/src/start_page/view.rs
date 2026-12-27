//! Chữ và gợi ý phím của trang mở đầu. Không nhận phím, chỉ hiện thông tin.

use std::path::Path;

use eframe::egui::{self, Label, RichText};

use crate::i18n::{t, tf};
use crate::theme;

/// Vẽ trang mở đầu trong `ui`, cho thư mục `root`.
pub fn show(ui: &mut egui::Ui, root: &Path) {
    let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned());
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.add(Label::new(RichText::new(crate::brand::NAME).font(theme::bold_font()).size(22.0)).selectable(false));
        ui.add_space(8.0);
        ui.add(Label::new(RichText::new(tf("start_page.folder", &[&name])).color(theme::palette().comment)).selectable(false));
        ui.add_space(24.0);
        for line in [t("start_page.quick_open"), t("start_page.new_file"), t("start_page.recent")] {
            ui.add(Label::new(line).selectable(false));
        }
    });
}
