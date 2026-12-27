//! Danh sách thư mục đã mở, mới nhất đứng đầu. Thư mục đang mở luôn ở vị trí 0.

use std::path::{Path, PathBuf};

/// Số thư mục nhớ tối đa.
pub const RECENT_LIMIT: usize = 20;

/// Đưa `root` lên đầu, bỏ bản cũ, và cắt theo `RECENT_LIMIT`.
pub fn remember(recent: &mut Vec<PathBuf>, root: &Path) {
    recent.retain(|folder| folder != root);
    recent.insert(0, root.to_path_buf());
    recent.truncate(RECENT_LIMIT);
}

/// Dựng danh sách từ dữ liệu đã lưu: bỏ bản trùng, giữ thứ tự, rồi đưa `current` lên đầu.
pub fn restore(saved: Vec<PathBuf>, current: &Path) -> Vec<PathBuf> {
    let mut recent = Vec::new();
    for folder in saved {
        if !recent.contains(&folder) {
            recent.push(folder);
        }
    }
    remember(&mut recent, current);
    recent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_without_duplicates_and_capped() {
        let mut recent = Vec::new();
        for i in 0..(RECENT_LIMIT + 5) {
            remember(&mut recent, Path::new(&format!("/f{i}")));
        }
        assert_eq!(recent.len(), RECENT_LIMIT);
        assert_eq!(recent[0], PathBuf::from(format!("/f{}", RECENT_LIMIT + 4)));
        remember(&mut recent, Path::new("/f10"));
        assert_eq!(recent[0], PathBuf::from("/f10"));
        assert_eq!(recent.iter().filter(|p| p.as_os_str() == "/f10").count(), 1);
    }

    #[test]
    fn restore_drops_duplicates_and_puts_current_first() {
        let saved = vec![PathBuf::from("/a"), PathBuf::from("/b"), PathBuf::from("/a")];
        assert_eq!(restore(saved, Path::new("/b")), [PathBuf::from("/b"), PathBuf::from("/a")]);
    }
}
