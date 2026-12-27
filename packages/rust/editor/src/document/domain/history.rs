//! Lịch sử hoàn tác để cất ra đĩa (ADR 0014). Chỉ là dữ liệu; `Document` tự kiểm tra trước khi dùng lại.

use std::path::Path;

use super::text::Pos;

/// Phần chữ tối đa được cất cho một file. Vượt thì bỏ các bước cũ nhất.
pub const HISTORY_LIMIT: usize = 1_000_000;

/// Chèn (`insert`) hoặc xóa `text` tại `at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub insert: bool,
    pub at: Pos,
    pub text: String,
}

/// Một lần Ctrl+Z: các bước theo thứ tự đã làm, và con trỏ trước, sau.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub steps: Vec<Step>,
    pub before: Pos,
    pub after: Pos,
}

/// Phần tử cuối của mỗi danh sách là lần kế tiếp sẽ được hoàn tác hoặc làm lại.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub undo: Vec<Change>,
    pub redo: Vec<Change>,
    /// Hai điều không đọc lại chắc chắn được từ văn bản: `"a\n"` có thể là một dòng có xuống dòng cuối file,
    /// hoặc hai dòng mà dòng sau trống; và file một dòng không cho biết kiểu xuống dòng.
    pub final_newline: bool,
    pub crlf: bool,
}

impl History {
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty() && self.redo.is_empty()
    }
}

/// File hay chứa bí mật thì không cất lịch sử, vì lịch sử có cả chữ đã xóa.
pub fn keeps_history(path: &Path) -> bool {
    let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    !(name.starts_with(".env") || name.ends_with(".pem") || name.ends_with(".key"))
}
