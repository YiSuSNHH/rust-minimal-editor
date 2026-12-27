//! Thanh trạng thái (`status_bar`) và các module con của nó: thông báo, vị trí con trỏ.
//! `status_bar` vẽ khung (panel đáy), còn nội dung cắm vào `left` và `right`.

use crate::i18n::tf;
use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui::{self, Align, Frame, Label, Layout, Margin, RichText};

use super::domain::Request;
use super::engine::{Frame as ShellFrame, Module};
use crate::document::engine::FileStore;
use crate::{notice, theme};
use editor::{Eol, Session};

pub type Shared = Rc<RefCell<Session<FileStore>>>;

pub struct StatusBar;

impl Module for StatusBar {
    fn view(&mut self, ui: &mut egui::Ui, slots: &mut dyn ShellFrame) -> Vec<Request> {
        egui::Panel::bottom("status")
            .frame(Frame::new().fill(theme::palette().current_line).inner_margin(Margin::symmetric(8, 3)))
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    slots.view("right", ui);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        slots.view("left", ui);
                    });
                });
            });
        Vec::new()
    }
}

/// Thông báo gần nhất của app. Lỗi màu đỏ, thông tin màu vàng.
pub struct Notice {
    pub bench: Shared,
}

impl Module for Notice {
    fn view(&mut self, ui: &mut egui::Ui, _slots: &mut dyn ShellFrame) -> Vec<Request> {
        let bench = self.bench.borrow();
        if let Some(current) = bench.notice() {
            let (text, error) = (notice::notice(current), current.is_error());
            ui.add_space(12.0);
            let color = if error { theme::palette().error } else { theme::palette().number };
            ui.add(Label::new(RichText::new(text).color(color)).selectable(false).truncate());
        }
        Vec::new()
    }
}

/// Dòng, cột, kiểu xuống dòng và mã hóa.
pub struct CursorInfo {
    pub bench: Shared,
}

impl Module for CursorInfo {
    fn view(&mut self, ui: &mut egui::Ui, _slots: &mut dyn ShellFrame) -> Vec<Request> {
        let bench = self.bench.borrow();
        let document = bench.editor().document();
        let cursor = document.cursor();
        let eol = if document.eol() == Eol::Crlf { "CRLF" } else { "LF" };
        let position = tf("window.status.position", &[&(cursor.line + 1).to_string(), &(cursor.col + 1).to_string(), eol]);
        ui.add(Label::new(position).selectable(false));
        Vec::new()
    }
}
