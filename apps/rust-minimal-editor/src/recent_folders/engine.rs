//! Danh sách thư mục đã mở cho Alt+R, lưu trong thư mục trạng thái: mỗi dòng một đường dẫn.
//! Không phải cấu hình nên không nằm trong thư mục `~/.config`.

use std::io;
use std::path::{Path, PathBuf};

use editor::{DocumentStore, StoreError};

use crate::document::engine::FileStore;

const FILE: &str = "recent.txt";

/// Đọc danh sách. Không có file hoặc đọc lỗi thì trả về rỗng, vì đây chỉ là gợi ý.
pub fn load(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(dir.join(FILE))
        .map(|text| text.lines().filter(|line| !line.trim().is_empty()).map(PathBuf::from).collect())
        .unwrap_or_default()
}

/// Ghi danh sách nguyên tử. Đường dẫn có xuống dòng thì bỏ qua, vì không lưu được trong một dòng.
pub fn save(dir: &Path, folders: &[PathBuf]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let text: String = folders
        .iter()
        .filter(|folder| !folder.to_string_lossy().contains('\n'))
        .map(|folder| format!("{}\n", folder.display()))
        .collect();
    FileStore.write(&dir.join(FILE), text.as_bytes()).map(|_| ()).map_err(|error| match error {
        StoreError::Io(error) => error,
        StoreError::HardLinked { links } => io::Error::other(crate::i18n::tf("recent_folders.hard_linked", &[&links.to_string()])),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_folders_come_back_in_the_same_order() {
        let dir = std::env::temp_dir().join(format!("yisus-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folders = vec![PathBuf::from("/a/one"), PathBuf::from("/b/two")];
        save(&dir, &folders).unwrap();
        assert_eq!(load(&dir), folders);
    }

    #[test]
    fn missing_file_gives_an_empty_list() {
        assert!(load(Path::new("/nonexistent/yisus-recent")).is_empty());
    }
}
