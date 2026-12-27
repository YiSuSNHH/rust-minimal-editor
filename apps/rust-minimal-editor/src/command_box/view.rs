use eframe::egui;

use crate::window::domain::Request;
use crate::window::engine::{Frame, Module};

/// Chỉ cắm ô đang mở vào ổ `prompt`. Không có ô nào thì không chiếm chỗ.
pub struct CommandBox;

impl Module for CommandBox {
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        frame.view("prompt", ui);
        Vec::new()
    }
}
