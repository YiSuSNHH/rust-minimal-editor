//! Loại thực thể: attribute nào, nằm được trong chuẩn nào, và mở ổ nào.

use crate::domain::attribute::AttributeSet;

/// Năm chuẩn ổ. Module khai báo chuẩn nó vừa, ổ khai báo chuẩn nó nhận.
/// `icons` là ổ của theme nhận bộ icon (ADR 0015). `language` là ổ của vùng soạn thảo nhận server ngôn ngữ (ADR 0018).
pub const STANDARDS: [&str; 5] = ["view", "item", "prompt", "icons", "language"];

pub fn is_standard(name: &str) -> bool {
    STANDARDS.contains(&name)
}

/// Cách ổ hiện các thứ đang cắm vào.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotMode {
    /// Hiện tất cả, xếp theo `order`.
    All,
    /// Luôn đúng một thứ, ban đầu là thứ có `order` nhỏ nhất.
    One,
    /// Hoặc không có gì, hoặc đúng một thứ.
    AtMostOne,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub key: String,
    /// Tên chuẩn mà ổ nhận.
    pub accepts: String,
    pub mode: SlotMode,
    /// Attribute mang trên mỗi relation cắm vào ổ này.
    pub attributes: AttributeSet,
}

impl Slot {
    pub fn new(key: &str, accepts: &str, mode: SlotMode, attributes: AttributeSet) -> Self {
        Self { key: key.into(), accepts: accepts.into(), mode, attributes }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtendedType {
    pub key: String,
    pub title: String,
    /// Các chuẩn mà loại này vừa. Rỗng nghĩa là không cắm được vào đâu, ví dụ cửa sổ hoặc theme.
    pub fits: Vec<String>,
    pub attributes: AttributeSet,
    pub slots: Vec<Slot>,
}

impl ExtendedType {
    pub fn new(key: &str, title: &str, fits: &[&str], attributes: AttributeSet) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            fits: fits.iter().map(|s| s.to_string()).collect(),
            attributes,
            slots: Vec::new(),
        }
    }

    pub fn with_slot(mut self, slot: Slot) -> Self {
        self.slots.push(slot);
        self
    }
}
