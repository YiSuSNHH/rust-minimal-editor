//! Tìm chuỗi trong toàn thư mục. Quét từng đợt nhỏ để giao diện không đứng.
//!
//! Bỏ qua thư mục `.git`, `target`, `node_modules`, file lớn hơn 1 MB và file không phải UTF-8.
//! Dừng ở `MAX_RESULTS` kết quả và báo đã cắt bớt.

pub mod query_box;

use std::path::{Path, PathBuf};

use super::domain::{Matcher, SearchOptions};
use crate::folder::domain::is_skipped;
use crate::engine::{DirectoryReader, DocumentStore};

pub const MAX_RESULTS: usize = 1_000;
pub const MAX_FILE_BYTES: u64 = 1_000_000;

/// Một chỗ khớp: file, dòng (từ 0), khoảng ký tự và dòng để xem trước.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectMatch {
    pub path: PathBuf,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub preview: String,
}

#[derive(Debug)]
pub struct ProjectSearch {
    query: String,
    matcher: Result<Matcher, String>,
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
    results: Vec<ProjectMatch>,
    truncated: bool,
}

impl ProjectSearch {
    /// Chưa đọc gì. Gọi `step` để quét. Chuỗi rỗng thì không có kết quả.
    /// Regex sai cú pháp thì không quét, `error` cho biết lỗi.
    pub fn new(root: PathBuf, query: &str, options: SearchOptions) -> Self {
        Self {
            query: query.to_string(),
            matcher: Matcher::new(query, options),
            dirs: vec![root],
            files: Vec::new(),
            results: Vec::new(),
            truncated: false,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn results(&self) -> &[ProjectMatch] {
        &self.results
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Lỗi của chuỗi tìm, hiện khi regex sai cú pháp.
    pub fn error(&self) -> Option<&str> {
        self.matcher.as_ref().err().map(String::as_str)
    }

    /// `true` khi đã quét hết hoặc đã cắt bớt.
    pub fn is_done(&self) -> bool {
        self.query.is_empty() || self.error().is_some() || self.truncated || (self.dirs.is_empty() && self.files.is_empty())
    }

    /// Xử lý tối đa `budget` mục, mỗi file hoặc thư mục là một mục. Trả `true` khi xong.
    pub fn step<S: DocumentStore + DirectoryReader>(&mut self, store: &S, budget: usize) -> bool {
        let mut left = budget.max(1);
        while left > 0 && !self.is_done() {
            left -= 1;
            if let Some(file) = self.files.pop() {
                self.scan_file(store, &file);
            } else if let Some(dir) = self.dirs.pop() {
                self.open_dir(store, &dir);
            }
        }
        self.is_done()
    }

    fn open_dir<S: DirectoryReader>(&mut self, store: &S, dir: &Path) {
        // Thư mục không đọc được thì bỏ qua, không dừng cả lượt quét.
        let Ok(entries) = store.read_dir(dir) else {
            return;
        };
        for entry in entries {
            if entry.is_dir {
                if !is_skipped(&entry.name) {
                    self.dirs.push(dir.join(entry.name));
                }
            } else {
                self.files.push(dir.join(entry.name));
            }
        }
    }

    fn scan_file<S: DocumentStore>(&mut self, store: &S, path: &Path) {
        let Ok(Some(stamp)) = store.stamp(path) else {
            return;
        };
        if stamp.len > MAX_FILE_BYTES {
            return;
        }
        let Ok(bytes) = store.read(path) else {
            return;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return;
        };
        for (index, line) in text.lines().enumerate() {
            for (start, end) in self.find_in(line) {
                if self.results.len() >= MAX_RESULTS {
                    self.truncated = true;
                    return;
                }
                self.results.push(ProjectMatch {
                    path: path.to_path_buf(),
                    line: index,
                    start,
                    end,
                    preview: line.trim().chars().take(160).collect(),
                });
            }
        }
    }

    /// Khớp theo chỉ số ký tự. Không phân biệt hoa thường thì đổi từng ký tự sang chữ thường,
    /// không đổi số lượng ký tự, nên vị trí vẫn đúng.
    fn find_in(&self, line: &str) -> Vec<(usize, usize)> {
        self.matcher.as_ref().map_or_else(|_| Vec::new(), |matcher| matcher.find(line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Stamp, StoreError};
    use crate::explorer::domain::Entry;
    use std::collections::BTreeMap;

    /// Đĩa giả: thư mục và file, file có thể lớn hoặc lỗi đọc.
    #[derive(Default)]
    struct Tree {
        files: BTreeMap<PathBuf, Vec<u8>>,
        reads: std::cell::Cell<usize>,
    }

    impl Tree {
        fn add(mut self, path: &str, bytes: &[u8]) -> Self {
            self.files.insert(path.into(), bytes.to_vec());
            self
        }
    }

    impl DocumentStore for Tree {
        fn stamp(&self, path: &Path) -> Result<Option<Stamp>, StoreError> {
            Ok(self.files.get(path).map(|bytes| Stamp {
                device: 0,
                inode: 0,
                len: if bytes.len() > 2_000_000 { 2_000_000 } else { bytes.len() as u64 },
                modified: (0, 0),
            }))
        }
        fn read(&self, path: &Path) -> Result<Vec<u8>, StoreError> {
            self.reads.set(self.reads.get() + 1);
            self.files.get(path).cloned().ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound).into())
        }
        fn write(&self, _: &Path, _: &[u8]) -> Result<Stamp, StoreError> {
            unreachable!("tìm kiếm không ghi file")
        }
    }

    impl DirectoryReader for Tree {
        fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, StoreError> {
            let mut out: BTreeMap<String, bool> = BTreeMap::new();
            for path in self.files.keys() {
                if let Ok(rest) = path.strip_prefix(dir) {
                    let mut parts = rest.components();
                    let first = parts.next().unwrap().as_os_str().to_string_lossy().into_owned();
                    out.insert(first, parts.next().is_some());
                }
            }
            if out.is_empty() && !self.files.keys().any(|p| p.starts_with(dir)) {
                return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
            }
            Ok(out.into_iter().map(|(name, is_dir)| Entry { name, is_dir }).collect())
        }
    }

    const EXACT: SearchOptions = SearchOptions { case_sensitive: true, whole_word: false, regex: false };

    fn run(tree: &Tree, query: &str, case_sensitive: bool) -> Vec<ProjectMatch> {
        let options = SearchOptions { case_sensitive, ..Default::default() };
        let mut search = ProjectSearch::new("/p".into(), query, options);
        while !search.step(tree, 1) {}
        search.results().to_vec()
    }

    #[test]
    fn finds_matches_across_folders_with_positions() {
        let tree = Tree::default().add("/p/a.md", b"x\nalpha alpha\n").add("/p/src/b.rs", b"no\nalpha");
        let found = run(&tree, "alpha", true);
        let at: Vec<(&str, usize, usize, usize)> =
            found.iter().map(|m| (m.path.to_str().unwrap(), m.line, m.start, m.end)).collect();
        assert_eq!(at, [("/p/a.md", 1, 0, 5), ("/p/a.md", 1, 6, 11), ("/p/src/b.rs", 1, 0, 5)]);
    }

    #[test]
    fn skips_big_binary_and_ignored_folders() {
        let tree = Tree::default()
            .add("/p/bin", &[0xff, b'a', b'l'])
            .add("/p/.git/config", b"alpha")
            .add("/p/target/out", b"alpha")
            .add("/p/node_modules/x.js", b"alpha")
            .add("/p/ok.txt", b"alpha");
        let found = run(&tree, "alpha", true);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, PathBuf::from("/p/ok.txt"));
    }

    #[test]
    fn case_folding_keeps_positions() {
        let tree = Tree::default().add("/p/a", "Việt VIỆT việt".as_bytes());
        assert_eq!(run(&tree, "việt", false).iter().map(|m| m.start).collect::<Vec<_>>(), [0, 5, 10]);
        assert_eq!(run(&tree, "việt", true).len(), 1);
    }

    #[test]
    fn stops_at_the_limit_and_says_so() {
        let body = "a\n".repeat(MAX_RESULTS + 50);
        let tree = Tree::default().add("/p/big.txt", body.as_bytes());
        let mut search = ProjectSearch::new("/p".into(), "a", EXACT);
        while !search.step(&tree, 1) {}
        assert_eq!(search.results().len(), MAX_RESULTS);
        assert!(search.truncated());
    }

    #[test]
    fn works_in_small_steps() {
        let tree = Tree::default().add("/p/a", b"alpha").add("/p/b", b"alpha").add("/p/c", b"alpha");
        let mut search = ProjectSearch::new("/p".into(), "alpha", EXACT);
        assert!(!search.step(&tree, 1), "lượt đầu chỉ mở thư mục gốc");
        assert_eq!(search.results().len(), 0);
        assert!(!search.step(&tree, 1));
        assert_eq!(search.results().len(), 1);
        while !search.step(&tree, 1) {}
        assert_eq!(search.results().len(), 3);
    }

    #[test]
    fn whole_word_and_regex_are_applied_to_files() {
        let tree = Tree::default().add("/p/a", b"alpha alphabet\nx a1 a22");
        let whole = SearchOptions { case_sensitive: true, whole_word: true, regex: false };
        let mut search = ProjectSearch::new("/p".into(), "alpha", whole);
        while !search.step(&tree, 1) {}
        assert_eq!(search.results().iter().map(|m| (m.line, m.start)).collect::<Vec<_>>(), [(0, 0)]);
        let regex = SearchOptions { regex: true, ..Default::default() };
        let mut search = ProjectSearch::new("/p".into(), r"a\d+", regex);
        while !search.step(&tree, 1) {}
        assert_eq!(search.results().iter().map(|m| (m.line, m.start, m.end)).collect::<Vec<_>>(), [(1, 2, 4), (1, 5, 8)]);
    }

    #[test]
    fn a_bad_regex_finds_nothing_and_says_why() {
        let tree = Tree::default().add("/p/a", b"alpha");
        let regex = SearchOptions { regex: true, ..Default::default() };
        let mut search = ProjectSearch::new("/p".into(), "(", regex);
        assert!(search.step(&tree, 1), "regex sai thì xong ngay");
        assert!(search.error().is_some());
        assert!(search.results().is_empty());
        assert_eq!(tree.reads.get(), 0);
    }

    #[test]
    fn empty_query_is_done_at_once() {
        let tree = Tree::default().add("/p/a", b"alpha");
        let mut search = ProjectSearch::new("/p".into(), "", EXACT);
        assert!(search.step(&tree, 1));
        assert_eq!(tree.reads.get(), 0);
    }
}
