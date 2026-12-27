use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};
use yisus_core_entity::{Value, Values};

use crate::theme;
use crate::window::domain::Request;
use crate::window::engine::{Child, Frame, Module};

#[derive(Default)]
pub struct Switcher {
    /// Ổ được chuyển, dạng `module.ổ`. Đặt bằng `set.of` trong layout.
    of: String,
}

impl Module for Switcher {
    fn configure(&mut self, values: &Values) {
        if let Some(Value::Text(of)) = values.get("of") {
            self.of = of.clone();
        }
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let requests = buttons(ui, &frame.list(&self.of));
        if frame.can_click() { requests } else { Vec::new() }
    }
}

/// Một nút cho mỗi view. Bấm nút của view đang chọn thì giữ nguyên, không đóng sidebar như Alt+1.
fn buttons(ui: &mut egui::Ui, children: &[Child]) -> Vec<Request> {
    let rect = ui.max_rect();
    let painter = ui.painter_at(rect);
    let mut requests = Vec::new();
    let mut left = rect.left() + 8.0;
    for child in children {
        let label = child.title.to_uppercase();
        let width = ui.ctx().fonts_mut(|f| label.chars().map(|c| f.glyph_width(&theme::bold_font(), c)).sum::<f32>()) + 16.0;
        let tab = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
        let response = ui.interact(tab, ui.id().with(&child.name), Sense::CLICK);
        let color = if child.is_active { theme::palette().ink } else { theme::palette().comment };
        painter.text(tab.center(), Align2::CENTER_CENTER, &label, theme::bold_font(), color);
        if child.is_active {
            let underline = Rect::from_min_max(pos2(tab.left() + 4.0, tab.bottom() - 2.0), pos2(tab.right() - 4.0, tab.bottom()));
            painter.rect_filled(underline, 0.0, theme::palette().ink);
        }
        if response.clicked() {
            requests.push(Request::Show(child.name.clone()));
        }
        left = tab.right() + 4.0;
    }
    requests
}

#[cfg(test)]
mod tests {
    use crate::testing::{App, text_at};
    use crate::window::engine::Module;

    /// Đứng thay cho một view mới.
    struct Blank;

    impl Module for Blank {}

    #[test]
    fn switcher_gains_a_button_for_a_third_view() {
        let mut app = App::with_layout("third", r#"{ "settings": { "plug": "sidebar.body", "order": 3 } }"#);
        app.gui.shell.install("settings", Box::new(Blank));
        let output = app.draw(Vec::new());
        for label in ["EXPLORER", "TÌM KIẾM", "CÀI ĐẶT"] {
            assert!(text_at(&output, label).is_some(), "thiếu nút {label}");
        }
    }

    #[test]
    fn switcher_follows_the_order() {
        let mut app = App::folder("order");
        let output = app.draw(Vec::new());
        assert!(text_at(&output, "EXPLORER").unwrap().x < text_at(&output, "TÌM KIẾM").unwrap().x);

        let mut app = App::with_layout("order-swapped", r#"{ "folder_search": { "plug": "sidebar.body", "order": 0 } }"#);
        let output = app.draw(Vec::new());
        assert!(text_at(&output, "TÌM KIẾM").unwrap().x < text_at(&output, "EXPLORER").unwrap().x);
    }

    #[test]
    fn layout_alone_moves_the_switcher_down_and_search_to_the_right() {
        let mut app = App::with_layout(
            "moved",
            r#"{ "switcher": { "plug": "sidebar.bottom", "order": 1 }, "folder_search": { "plug": "window.right", "order": 1 } }"#,
        );
        app.draw(Vec::new());
        let output = app.draw(Vec::new());
        assert!(text_at(&output, "EXPLORER").unwrap().y > 400.0, "switcher xuống đáy sidebar");
        assert!(text_at(&output, "Gõ rồi Enter để tìm").unwrap().x > 500.0, "ô tìm sang bên phải");
    }
}
