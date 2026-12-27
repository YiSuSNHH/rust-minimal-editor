//! Trạng thái file cho explorer: lỗi, cảnh báo, thay đổi so với git (ADR 0021). Chỉ là quy tắc, không vẽ gì.

pub mod domain;

pub use domain::{GitChange, Mark, Status, folder_mark, merge, parse_porcelain};
