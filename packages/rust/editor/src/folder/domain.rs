//! Quy tắc quét thư mục dùng chung cho Ctrl+P và Tìm trong thư mục.

/// Thư mục không quét: phụ thuộc, sản phẩm build và dữ liệu git.
pub const SKIPPED_DIRS: &[&str] = &[".git", "target", "node_modules"];

pub fn is_skipped(name: &str) -> bool {
    SKIPPED_DIRS.contains(&name)
}
