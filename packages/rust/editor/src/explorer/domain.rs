//! Cây thư mục của sidebar trong bộ nhớ: nhánh mở, mục đang chọn. Không tự đọc đĩa,
//! danh sách mục do phiên làm việc đưa vào.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Một mục trong thư mục.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
}

/// Một dòng đang hiển thị trên sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

/// Thứ tự hiện: thư mục trước, rồi theo tên. Ẩn `.git`.
pub fn arrange(entries: &mut Vec<Entry>) {
    entries.retain(|entry| entry.name != ".git");
    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase(), entry.name.clone()));
}

#[derive(Debug)]
pub struct Explorer {
    root: PathBuf,
    expanded: BTreeSet<PathBuf>,
    children: BTreeMap<PathBuf, Vec<Entry>>,
    rows: Vec<Row>,
    selected: usize,
}

impl Explorer {
    /// Cây rỗng. Nội dung được nạp bằng `load`, lúc sidebar mở.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            expanded: BTreeSet::new(),
            children: BTreeMap::new(),
            rows: Vec::new(),
            selected: 0,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn selected_row(&self) -> Option<&Row> {
        self.rows.get(self.selected)
    }

    /// Các thư mục đang mở, không kể gốc.
    pub fn expanded(&self) -> impl Iterator<Item = &Path> {
        self.expanded.iter().map(PathBuf::as_path)
    }

    /// Thay nội dung nhiều thư mục rồi dựng lại các dòng một lần. Thư mục xếp trước, ẩn `.git`.
    pub fn load(&mut self, listings: impl IntoIterator<Item = (PathBuf, Vec<Entry>)>) {
        for (dir, mut entries) in listings {
            arrange(&mut entries);
            self.children.insert(dir, entries);
        }
        self.rebuild();
    }

    /// Mở một nhánh với nội dung vừa đọc.
    pub fn open(&mut self, dir: PathBuf, entries: Vec<Entry>) {
        self.expanded.insert(dir.clone());
        self.load([(dir, entries)]);
    }

    pub fn close(&mut self, dir: &Path) {
        self.expanded.remove(dir);
        self.rebuild();
    }

    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.rows.len().saturating_sub(1));
    }

    /// Chọn mục theo đường dẫn. Mục không hiện thì giữ nguyên.
    pub fn select_path(&mut self, path: &Path) {
        if let Some(index) = self.rows.iter().position(|row| row.path == path) {
            self.selected = index;
        }
    }

    /// Nơi mục mới được tạo: folder đang chọn, hoặc folder chứa file đang chọn.
    pub fn target_dir(&self) -> PathBuf {
        match self.selected_row() {
            Some(row) if row.is_dir => row.path.clone(),
            Some(row) => row.path.parent().map_or_else(|| self.root.clone(), Path::to_path_buf),
            None => self.root.clone(),
        }
    }

    pub fn move_up(&mut self) {
        self.select(self.selected.saturating_sub(1));
    }

    pub fn move_down(&mut self) {
        self.select(self.selected.saturating_add(1));
    }

    /// Mũi tên trái: đóng thư mục đang mở, không thì nhảy lên thư mục cha.
    pub fn collapse(&mut self) {
        let Some(row) = self.selected_row().cloned() else {
            return;
        };
        if row.expanded {
            self.close(&row.path);
        } else if let Some(parent) = row.path.parent()
            && let Some(index) = self.rows.iter().position(|r| r.path == parent)
        {
            self.selected = index;
        }
    }

    fn rebuild(&mut self) {
        let keep = self.selected_row().map(|row| row.path.clone());
        let mut rows = Vec::new();
        self.push_children(&self.root, 0, &mut rows);
        self.rows = rows;
        let index = keep
            .and_then(|path| self.rows.iter().position(|row| row.path == path))
            .unwrap_or(self.selected);
        self.select(index);
    }

    fn push_children(&self, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
        for entry in self.children.get(dir).into_iter().flatten() {
            let path = dir.join(&entry.name);
            let expanded = entry.is_dir && self.expanded.contains(&path);
            rows.push(Row {
                path: path.clone(),
                name: entry.name.clone(),
                depth,
                is_dir: entry.is_dir,
                expanded,
            });
            if expanded {
                self.push_children(&path, depth + 1, rows);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry { name: name.into(), is_dir }
    }

    fn names(explorer: &Explorer) -> Vec<String> {
        explorer.rows().iter().map(|r| format!("{}{}", "  ".repeat(r.depth), r.name)).collect()
    }

    #[test]
    fn folders_first_hide_git_and_toggle() {
        let mut explorer = Explorer::new("/p".into());
        explorer.load([("/p".into(), vec![entry("b.md", false), entry("src", true), entry(".git", true)])]);
        assert_eq!(names(&explorer), ["src", "b.md"]);
        explorer.open("/p/src".into(), vec![entry("main.rs", false)]);
        assert_eq!(names(&explorer), ["src", "  main.rs", "b.md"]);
        explorer.move_down();
        assert_eq!(explorer.selected_row().unwrap().path, Path::new("/p/src/main.rs"));
        explorer.collapse();
        assert_eq!(explorer.selected(), 0);
        explorer.collapse();
        assert_eq!(names(&explorer), ["src", "b.md"]);
    }

    #[test]
    fn reload_keeps_the_selected_file() {
        let mut explorer = Explorer::new("/p".into());
        explorer.load([("/p".into(), vec![entry("b", false), entry("c", false)])]);
        explorer.move_down();
        explorer.load([("/p".into(), vec![entry("a", false), entry("b", false), entry("c", false)])]);
        assert_eq!(explorer.selected_row().unwrap().name, "c");
    }
}
