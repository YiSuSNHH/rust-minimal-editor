use eframe::egui::{self, Rect, UiBuilder, pos2, vec2};

use crate::window::domain::Request;
use crate::window::engine::{Frame, Module};

/// Chiều cao hàng trên và hàng dưới.
const ROW: f32 = 30.0;

pub struct Sidebar;

impl Module for Sidebar {
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let area = ui.available_rect_before_wrap();
        let header = Rect::from_min_size(area.min, vec2(area.width(), ROW));
        // Ổ `bottom` trống thì không chiếm chỗ.
        let footer = if frame.list("bottom").is_empty() { 0.0 } else { ROW };
        let body = Rect::from_min_max(pos2(area.left(), header.bottom()), pos2(area.right(), area.bottom() - footer));
        let bottom = Rect::from_min_max(pos2(area.left(), body.bottom()), area.max);
        for (slot, rect) in [("top", header), ("body", body), ("bottom", bottom)] {
            if rect.height() > 0.0 {
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| frame.view(slot, ui));
            }
        }
        ui.allocate_rect(area, egui::Sense::hover());
        Vec::new()
    }
}
