//! Trạng thái ô tìm trong file (Ctrl+F).

use crate::document::domain::text::Pos;
use crate::folder_search::domain::SearchOptions;

/// Ô tìm. `anchor` là vị trí con trỏ lúc mở ô, mỗi lần gõ sẽ tìm từ đây. `options` là ba công tắc Aa, ab, .*.
#[derive(Debug)]
pub struct FindState {
    pub query: String,
    pub options: SearchOptions,
    pub(crate) anchor: Pos,
}

impl FindState {
    /// Vị trí con trỏ lúc mở ô.
    pub fn anchor(&self) -> Pos {
        self.anchor
    }

    pub fn new(anchor: Pos) -> Self {
        Self { query: String::new(), options: SearchOptions::default(), anchor }
    }
}
