use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};

use crate::theme;
use crate::window::domain::Request;
use crate::window::engine::{Frame, Module};

pub struct SettingsButton;

impl Module for SettingsButton {
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let rect = ui.max_rect();
        let gear = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(22.0, 22.0));
        let response = ui.interact(gear, ui.id().with("gear"), Sense::CLICK);
        let open = frame.list("window.float").iter().any(|child| child.name == crate::settings::NAME && child.is_active);
        let color = if open { theme::palette().ink } else { theme::palette().comment };
        ui.painter_at(rect).text(gear.center(), Align2::CENTER_CENTER, "⚙", theme::font(), color);
        if response.clicked() && frame.can_click() { vec![Request::Run("settings.open")] } else { Vec::new() }
    }
}
