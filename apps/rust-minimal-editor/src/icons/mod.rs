//! Icon cho explorer. Bộ icon là entity `icon-theme` cắm vào ổ `theme.icons` (ADR 0015).
//! Explorer chỉ hỏi "có icon cho dòng này không", không biết đang dùng bộ nào.

mod domain;
pub mod engine;
mod view;

use std::path::Path;
use std::sync::OnceLock;

pub use domain::IconSet;
pub use view::paint;

static ACTIVE: OnceLock<IconSet> = OnceLock::new();

/// Đặt bộ icon đang dùng. Chỉ lần đầu có tác dụng, như bảng màu.
pub fn activate(set: Option<IconSet>) {
    if let Some(set) = set {
        let _ = ACTIVE.set(set);
    }
}

/// Icon cho một dòng của explorer, hoặc `None` để giữ ký hiệu chữ.
pub fn for_row(name: &str, is_dir: bool, expanded: bool) -> Option<&'static Path> {
    let set = ACTIVE.get()?;
    if is_dir { set.folder(name, expanded) } else { set.file(name) }
}
