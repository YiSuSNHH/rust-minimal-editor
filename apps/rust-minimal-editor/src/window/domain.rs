//! Kiểu chung của khung: đầu vào, chuyển động, yêu cầu giữa module và ô gõ dùng chung.
//! Không có egui ở đây, nên test được không cần cửa sổ.

/// Chuyển động con trỏ, không kèm số dòng.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    /// Ctrl+mũi tên trái và phải: nhảy theo từ.
    WordLeft,
    WordRight,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Đầu vào đã chuẩn hóa từ bàn phím và bộ gõ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Text(String),
    Paste(String),
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Move { motion: Motion, extend: bool },
}

/// Một tổ hợp phím vừa bấm, chưa biết nó gắn với lệnh nào.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Tên phím chữ thường.
    pub key: String,
}

impl Chord {
    pub fn ctrl(key: &str) -> Self {
        Self { ctrl: true, alt: false, shift: false, key: key.into() }
    }
}

/// Việc một module nhờ khung làm. Module không gọi module khác trực tiếp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Chạy lệnh theo tên.
    Run(&'static str),
    /// Hiện module và đưa focus vào nó.
    Show(String),
    /// Chỉ đổi focus, không đóng ô lệnh.
    Focus(String),
    /// Hiện module trong ổ của nó mà không đổi focus hay ô đang mở.
    Reveal(String),
    /// Người dùng đổi một cài đặt: đưa giá trị mới cho module đó.
    Configure { name: String, key: String, value: yisus_core_entity::Value },
    /// Người dùng chuyển module sang ổ khác.
    Place { name: String, target: String, slot: String },
    Toggle(String),
    Close(String),
    Copy(String),
    Notify { text: String, is_error: bool },
    Quit,
}

/// Ô gõ dùng chung. `all` là đang chọn hết: gõ, dán hoặc Backspace sẽ thay toàn bộ chữ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextBox {
    text: String,
    all: bool,
}

impl TextBox {
    pub fn new(text: &str) -> Self {
        Self { text: text.into(), all: false }
    }

    /// Chèn chữ. Bỏ ký tự điều khiển. Đang chọn hết thì thay hết.
    pub fn insert(&mut self, chunk: &str) {
        if self.all {
            self.text.clear();
            self.all = false;
        }
        self.text.extend(chunk.chars().filter(|c| !c.is_control()));
    }

    pub fn backspace(&mut self) {
        if self.all {
            self.text.clear();
            self.all = false;
        } else {
            self.text.pop();
        }
    }

    pub fn select_all(&mut self) {
        self.all = !self.text.is_empty();
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_all_selected(&self) -> bool {
        self.all
    }

    pub fn take(&mut self) -> String {
        self.all = false;
        std::mem::take(&mut self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_replaces_a_full_selection() {
        let mut box_ = TextBox::new("cũ");
        box_.select_all();
        assert!(box_.is_all_selected());
        box_.insert("mới");
        assert_eq!(box_.text(), "mới");
        assert!(!box_.is_all_selected());
    }

    #[test]
    fn control_characters_are_dropped_and_backspace_removes_one_char() {
        let mut box_ = TextBox::default();
        box_.insert("a\u{7}bc");
        assert_eq!(box_.text(), "abc");
        box_.backspace();
        assert_eq!(box_.text(), "ab");
    }

    #[test]
    fn backspace_on_a_full_selection_clears_everything() {
        let mut box_ = TextBox::new("abc");
        box_.select_all();
        box_.backspace();
        assert_eq!(box_.text(), "");
    }

    #[test]
    fn take_returns_the_text_and_clears_the_selection() {
        let mut box_ = TextBox::new("x");
        box_.select_all();
        assert_eq!(box_.take(), "x");
        assert_eq!(box_.text(), "");
        assert!(!box_.is_all_selected());
    }

    #[test]
    fn select_all_on_empty_text_selects_nothing() {
        let mut box_ = TextBox::default();
        box_.select_all();
        assert!(!box_.is_all_selected());
    }
}
