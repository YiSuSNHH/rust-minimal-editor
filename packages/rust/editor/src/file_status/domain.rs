//! Gộp lỗi, cảnh báo và thay đổi git thành một màu cho từng file, rồi tổng hợp lên folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Màu của một file hoặc folder. Thứ tự khai báo là thứ tự nặng nhẹ: lớn hơn thì nổi hơn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Clean,
    /// Mới, git chưa theo dõi hoặc đã `git add`.
    Added,
    /// Đã sửa so với git.
    Changed,
    Warning,
    Error,
}

/// Thay đổi của một file so với git.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitChange {
    Modified,
    Added,
}

/// Mọi thứ explorer cần biết về một file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub errors: usize,
    pub warnings: usize,
    pub git: Option<GitChange>,
}

impl Status {
    /// Lỗi thắng cảnh báo, cảnh báo thắng thay đổi git.
    pub fn mark(&self) -> Mark {
        if self.errors > 0 {
            Mark::Error
        } else if self.warnings > 0 {
            Mark::Warning
        } else {
            match self.git {
                Some(GitChange::Modified) => Mark::Changed,
                Some(GitChange::Added) => Mark::Added,
                None => Mark::Clean,
            }
        }
    }
}

/// Gộp số lỗi và cảnh báo của từng file (`(đường dẫn, lỗi, cảnh báo)`) với thay đổi git.
/// File chỉ có thay đổi git vẫn có mặt; file không có gì thì không có mặt.
pub fn merge(
    diagnostics: impl IntoIterator<Item = (PathBuf, usize, usize)>,
    git: &BTreeMap<PathBuf, GitChange>,
) -> BTreeMap<PathBuf, Status> {
    let mut out: BTreeMap<PathBuf, Status> = BTreeMap::new();
    for (path, errors, warnings) in diagnostics {
        if errors > 0 || warnings > 0 {
            let status = out.entry(path).or_default();
            status.errors = errors;
            status.warnings = warnings;
        }
    }
    for (path, change) in git {
        out.entry(path.clone()).or_default().git = Some(*change);
    }
    out
}

/// Màu nặng nhất của mọi file nằm trong `folder`, kể cả folder đang đóng. Không có file nào thì `Clean`.
pub fn folder_mark(files: &BTreeMap<PathBuf, Status>, folder: &Path) -> Mark {
    files
        .iter()
        .filter(|(path, _)| path.starts_with(folder))
        .map(|(_, status)| status.mark())
        .max()
        .unwrap_or(Mark::Clean)
}

/// Đọc `git status --porcelain=v1 -z`. Đường dẫn trả về tương đối với gốc repo.
/// Xóa thì bỏ qua (file không còn để tô). Tên đổi lấy tên mới và bỏ tên cũ.
pub fn parse_porcelain(bytes: &[u8]) -> BTreeMap<PathBuf, GitChange> {
    let mut out = BTreeMap::new();
    let mut parts = bytes.split(|byte| *byte == 0);
    while let Some(entry) = parts.next() {
        if entry.len() < 4 {
            continue;
        }
        let (x, y) = (entry[0], entry[1]);
        let path = PathBuf::from(String::from_utf8_lossy(&entry[3..]).into_owned());
        // Đổi tên hoặc sao chép: token kế tiếp là đường dẫn cũ, không phải một mục.
        if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
            parts.next();
        }
        let change = match (x, y) {
            (b'!', _) => continue,
            (b'?' | b'A', _) => GitChange::Added,
            (b'D', _) | (_, b'D') => continue,
            _ => GitChange::Modified,
        };
        out.insert(path, change);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(errors: usize, warnings: usize, git: Option<GitChange>) -> Status {
        Status { errors, warnings, git }
    }

    #[test]
    fn errors_beat_warnings_beat_changes_beat_new_files() {
        assert_eq!(status(1, 5, Some(GitChange::Modified)).mark(), Mark::Error);
        assert_eq!(status(0, 1, Some(GitChange::Modified)).mark(), Mark::Warning);
        assert_eq!(status(0, 0, Some(GitChange::Modified)).mark(), Mark::Changed);
        assert_eq!(status(0, 0, Some(GitChange::Added)).mark(), Mark::Added);
        assert_eq!(status(0, 0, None).mark(), Mark::Clean);
    }

    #[test]
    fn a_folder_takes_the_worst_mark_of_everything_inside_even_when_closed() {
        let files = merge(
            [(PathBuf::from("/p/src/deep/a.rs"), 1, 0), (PathBuf::from("/p/src/b.rs"), 0, 2)],
            &BTreeMap::from([(PathBuf::from("/p/docs/c.md"), GitChange::Modified)]),
        );
        assert_eq!(folder_mark(&files, Path::new("/p/src")), Mark::Error);
        assert_eq!(folder_mark(&files, Path::new("/p/docs")), Mark::Changed);
        assert_eq!(folder_mark(&files, Path::new("/p/other")), Mark::Clean);
    }

    #[test]
    fn a_sibling_with_a_longer_name_is_not_inside_the_folder() {
        let files = merge([(PathBuf::from("/p/src2/a.rs"), 1, 0)], &BTreeMap::new());
        assert_eq!(folder_mark(&files, Path::new("/p/src")), Mark::Clean);
    }

    #[test]
    fn a_file_with_only_a_warning_or_only_git_is_kept_and_a_clean_one_is_not() {
        let files = merge([(PathBuf::from("/p/a"), 0, 0), (PathBuf::from("/p/b"), 0, 1)], &BTreeMap::new());
        assert_eq!(files.len(), 1);
        assert_eq!(files[Path::new("/p/b")].mark(), Mark::Warning);
    }

    #[test]
    fn porcelain_gives_changed_and_new_files_and_skips_deleted_renamed_old_and_ignored() {
        let text = b" M a.rs\0?? new file.md\0R  b.rs\0a.rs\0A  c.rs\0 D gone.rs\0!! target/\0M  d.rs\0";
        let changes = parse_porcelain(text);
        assert_eq!(changes.get(Path::new("a.rs")), Some(&GitChange::Modified));
        assert_eq!(changes.get(Path::new("new file.md")), Some(&GitChange::Added));
        assert_eq!(changes.get(Path::new("b.rs")), Some(&GitChange::Modified), "tên đổi lấy tên mới");
        assert_eq!(changes.get(Path::new("c.rs")), Some(&GitChange::Added));
        assert_eq!(changes.get(Path::new("gone.rs")), None);
        assert_eq!(changes.get(Path::new("target/")), None);
        assert_eq!(changes.get(Path::new("d.rs")), Some(&GitChange::Modified), "đã add và sửa vẫn là thay đổi");
        assert_eq!(changes.len(), 5);
    }

    #[test]
    fn empty_or_broken_output_gives_no_changes() {
        assert!(parse_porcelain(b"").is_empty());
        assert!(parse_porcelain(b"x\0ab\0").is_empty());
    }
}
