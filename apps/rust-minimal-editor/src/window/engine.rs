//! Trait Module: điểm cắm của mọi thứ vào khung.

use eframe::egui;
use yisus_core_entity::Values;

use super::domain::{Chord, Input, Request};

/// Một module đang cắm trong ổ.
pub struct Child {
    pub name: String,
    pub title: String,
    pub is_active: bool,
}

/// Một module có thể chuyển chỗ, cho trang cài đặt.
pub struct Placement {
    pub name: String,
    pub title: String,
    /// Chỗ đang cắm và các chỗ cắm được, dạng `module.ổ`.
    pub current: String,
    pub options: Vec<String>,
}

/// Những gì khung cho module biết và làm giúp trong lúc vẽ.
pub trait Frame {
    /// Chữ bộ gõ đang soạn.
    fn preedit(&self) -> &str;
    /// Module đang vẽ có nhận phím không.
    fn focused(&self) -> bool;
    /// Bấm chuột có tác dụng không. Sai khi ô lệnh đang mở bắt người dùng trả lời trước.
    fn can_click(&self) -> bool;
    /// Mọi module trong một ổ, kể cả đang ẩn. `slot` là tên ổ của mình, hoặc `module.ổ`.
    fn list(&self, slot: &str) -> Vec<Child>;
    /// Module nào cắm được ở hơn một chỗ.
    fn places(&self) -> Vec<Placement>;
    /// Giá trị gợi ý cho một cài đặt, do module nào đó cung cấp.
    fn suggestions(&self, key: &str) -> Option<Vec<String>>;
    /// Vẽ các module con đang hiện trong một ổ (ví dụ `status_bar.left`).
    /// Module chứa không biết tên con.
    fn view(&mut self, slot: &str, ui: &mut egui::Ui);
}

/// Kết quả tra một tổ hợp phím.
pub enum Resolved {
    Nothing,
    /// Chạy lệnh này; `owner` nhận nếu `top` và `focus` không nhận.
    /// `focused`: gửi cho ô lệnh và module đang focus trước `owner`.
    Command { name: &'static str, owner: &'static str, focused: bool },
    /// Tổ hợp đã được dùng hết, ví dụ làm phím mới đang gán.
    Done,
}

/// Bảng phím. Khung không biết bên trong có lệnh gì.
pub trait Bindings {
    fn takes(&self, chord: &Chord) -> bool;
    /// Đường đi của một lệnh gọi theo tên (nút bấm trong module).
    fn route(&self, name: &'static str) -> Resolved;
    fn resolve(&mut self, chord: &Chord) -> Resolved;
}

pub trait Module {
    /// Vẽ module. Trả các yêu cầu muốn gửi cho khung.
    fn view(&mut self, _ui: &mut egui::Ui, _frame: &mut dyn Frame) -> Vec<Request> {
        vec![]
    }
    /// Giá trị của mọi attribute, đã điền mặc định.
    fn configure(&mut self, _values: &Values) {}
    fn handle(&mut self, _input: &Input) -> Vec<Request> {
        vec![]
    }
    /// `None` nghĩa là module này không nhận lệnh.
    fn command(&mut self, _name: &str) -> Option<Vec<Request>> {
        None
    }
    /// Chỉ hỏi khi module là ô lệnh đang mở.
    fn accepts(&self, _command: &str) -> bool {
        true
    }
    fn key_started(&mut self) {}
    /// Đang giữ bàn phím dù không có focus, ví dụ hộp đang mở.
    fn captures(&self) -> bool {
        false
    }
    /// Vừa được `Show`, kể cả khi đang hiện sẵn.
    fn activated(&mut self) {}
    /// Ô lệnh này vừa thôi làm `top`: bỏ trạng thái đang gõ.
    fn dismissed(&mut self) {}
    /// Đang mở thì phải trả lời xong mới bấm chuột được chỗ khác.
    fn modal(&self) -> bool {
        false
    }
    /// Cho test đọc trạng thái bên trong module.
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        None
    }
    #[cfg(test)]
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }
    fn shown(&mut self) -> Vec<Request> {
        vec![]
    }
    /// Việc nền. `true` nghĩa là cần được gọi tiếp.
    fn tick(&mut self) -> bool {
        false
    }
    fn suggestions(&self, _key: &str) -> Option<Vec<String>> {
        None
    }
    fn window_title(&self) -> Option<String> {
        None
    }
}
