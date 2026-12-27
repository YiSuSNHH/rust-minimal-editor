//! Thư mục đang mở. `version` tăng mỗi khi gốc đổi, để phần khác biết phải làm mới kết quả cũ.

use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Folder {
    root: PathBuf,
    version: u64,
}

impl Folder {
    pub fn new(root: PathBuf) -> Self {
        Self { root, version: 0 }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// Nội dung thư mục vừa đổi (app tạo file mới): tăng `version` để cây được đọc lại.
    pub fn touch(&mut self) {
        self.version += 1;
    }

    /// Đổi gốc sang `root` và tăng `version`.
    pub fn change(&mut self, root: PathBuf) {
        self.root = root;
        self.version += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_changes_only_when_root_changes() {
        let mut folder = Folder::new(PathBuf::from("/a"));
        assert_eq!(folder.version(), 0);
        folder.change(PathBuf::from("/b"));
        assert_eq!(folder.root(), Path::new("/b"));
        assert_eq!(folder.version(), 1);
    }
}
