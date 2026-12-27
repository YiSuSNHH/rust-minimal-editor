//! Danh sách file trong thư mục gốc cho Ctrl+P. Quét từng thư mục một, mỗi đợt tối đa vài thư mục,
//! để giao diện không đứng. Bỏ `.git`, `target`, `node_modules`. Dừng ở `MAX_INDEXED` file và báo đã cắt.

use std::path::{Path, PathBuf};

use crate::folder::domain::is_skipped;
use crate::engine::DirectoryReader;

pub const MAX_INDEXED: usize = 20_000;

#[derive(Debug)]
pub struct FileIndex {
    root: PathBuf,
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
    truncated: bool,
}

impl FileIndex {
    pub fn new(root: PathBuf) -> Self {
        Self { dirs: vec![root.clone()], root, files: Vec::new(), truncated: false }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Đường dẫn đầy đủ của các file đã tìm thấy.
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Đọc tối đa `budget` thư mục. Trả `true` khi đã quét xong hoặc đã cắt.
    pub fn step<S: DirectoryReader>(&mut self, store: &S, budget: usize) -> bool {
        let mut left = budget.max(1);
        while left > 0 && !self.is_done() {
            left -= 1;
            let Some(dir) = self.dirs.pop() else {
                break;
            };
            // Thư mục không đọc được thì bỏ qua, không dừng cả lượt quét.
            let Ok(entries) = store.read_dir(&dir) else {
                continue;
            };
            for entry in entries {
                if entry.is_dir {
                    if !is_skipped(&entry.name) {
                        self.dirs.push(dir.join(entry.name));
                    }
                } else if self.files.len() >= MAX_INDEXED {
                    self.truncated = true;
                    break;
                } else {
                    self.files.push(dir.join(entry.name));
                }
            }
        }
        self.is_done()
    }

    pub fn is_done(&self) -> bool {
        self.truncated || self.dirs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::domain::Entry;
    use crate::engine::{Stamp, StoreError};
    use std::collections::BTreeMap;

    /// Cây thư mục giả: thư mục → danh sách (tên, là thư mục).
    #[derive(Default)]
    struct Tree(BTreeMap<PathBuf, Vec<(String, bool)>>);

    impl DirectoryReader for Tree {
        fn read_dir(&self, path: &Path) -> Result<Vec<Entry>, StoreError> {
            let entries = self.0.get(path).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
            Ok(entries.iter().map(|(name, is_dir)| Entry { name: name.clone(), is_dir: *is_dir }).collect())
        }
    }

    impl crate::engine::DocumentStore for Tree {
        fn stamp(&self, _: &Path) -> Result<Option<Stamp>, StoreError> {
            Ok(None)
        }
        fn read(&self, _: &Path) -> Result<Vec<u8>, StoreError> {
            unreachable!("chỉ liệt kê thư mục")
        }
        fn write(&self, _: &Path, _: &[u8]) -> Result<Stamp, StoreError> {
            unreachable!("chỉ liệt kê thư mục")
        }
    }

    fn tree() -> Tree {
        let mut map = BTreeMap::new();
        map.insert(PathBuf::from("/r"), vec![("a.md".into(), false), ("src".into(), true), (".git".into(), true)]);
        map.insert(PathBuf::from("/r/src"), vec![("b.rs".into(), false)]);
        map.insert(PathBuf::from("/r/.git"), vec![("config".into(), false)]);
        Tree(map)
    }

    #[test]
    fn lists_files_in_subfolders_and_skips_git() {
        let store = tree();
        let mut index = FileIndex::new(PathBuf::from("/r"));
        while !index.step(&store, 1) {}
        let mut found: Vec<_> = index.files().to_vec();
        found.sort();
        assert_eq!(found, vec![PathBuf::from("/r/a.md"), PathBuf::from("/r/src/b.rs")]);
    }

    #[test]
    fn each_step_reads_at_most_the_budget_of_folders() {
        let store = tree();
        let mut index = FileIndex::new(PathBuf::from("/r"));
        assert!(!index.step(&store, 1), "chỉ đọc thư mục gốc, chưa xong");
        assert_eq!(index.files().len(), 1);
    }
}
