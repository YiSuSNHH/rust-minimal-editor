//! Các tab đang mở và đoạn chọn chờ áp dụng. Không biết overlay, thông báo hay thư mục.
//! Đĩa được truyền vào từng lệnh qua `&S`, nên `Documents` không giữ cổng nào.

pub mod auto_save;
pub mod editor;
pub mod histories;
pub mod tabs;

use std::path::{Path, PathBuf};

use crate::document::domain::text::Pos;
use crate::file_view::domain::Lang;
use crate::engine::DocumentStore;
use crate::document::service::editor::{Editor, EditorError};
use crate::document::service::tabs::Tabs;

/// Việc tiếp theo sau một thao tác. `Ask` nghĩa là tab đang chọn còn thay đổi và phải hỏi người dùng.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Stay,
    Ask,
    Quit,
}

pub struct Documents {
    tabs: Tabs,
    /// Đoạn cần chọn sau khi mở file từ kết quả tìm.
    pending_select: Option<(Pos, Pos)>,
}

impl Documents {
    pub fn new(editor: Editor) -> Self {
        Self { tabs: Tabs::new(editor), pending_select: None }
    }

    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    pub fn active(&self) -> &Editor {
        self.tabs.active().editor()
    }

    /// Tab đang chọn, để đổi cách xem của nó.
    pub fn active_tab_mut(&mut self) -> &mut crate::document::service::tabs::Tab {
        self.tabs.active_mut()
    }

    pub fn move_tab(&mut self, id: tabs::TabId, to: tabs::TabDrop) -> bool {
        self.tabs.move_tab(id, to)
    }

    pub fn resize(&mut self, split: usize, ratio: f32) {
        self.tabs.layout_mut().set_ratio(split, ratio);
    }

    /// Cách xem của tab đang chọn.
    pub fn view(&self) -> crate::file_view::domain::ViewKind {
        self.tabs.active().view()
    }

    pub fn active_mut(&mut self) -> &mut Editor {
        self.tabs.active_mut().editor_mut()
    }

    pub fn lang(&self) -> Lang {
        self.tabs.active().lang()
    }

    /// Đọc lại những tab có file nằm trong `paths` và chưa sửa gì. Đọc lỗi thì giữ nguyên tab;
    /// lần lưu sau sẽ báo xung đột. Trả `true` khi có tab đổi nội dung.
    pub fn reload_changed<S: DocumentStore + ?Sized>(&mut self, store: &S, paths: &[PathBuf]) -> bool {
        let mut changed = false;
        for tab in self.tabs.iter_mut() {
            if tab.editor().path().is_some_and(|path| paths.iter().any(|p| p == path)) {
                changed |= tab.editor_mut().reload_if_changed(store).unwrap_or(false);
            }
        }
        changed
    }

    pub fn follow_move(&mut self, from: &Path, to: &Path) {
        for tab in self.tabs.iter_mut() {
            tab.editor_mut().follow_move(from, to);
        }
    }

    pub fn find(&self, path: &Path) -> Option<usize> {
        self.tabs.find(path)
    }

    pub fn activate(&mut self, index: usize) -> bool {
        self.tabs.activate(index)
    }

    pub fn next_index(&self) -> usize {
        self.tabs.next_index()
    }

    pub fn prev_index(&self) -> usize {
        self.tabs.prev_index()
    }

    pub fn remove_active(&mut self) {
        self.tabs.remove_active();
    }

    /// Đóng tab đang chọn. Còn thay đổi thì trả `Ask` và giữ nguyên tab.
    pub fn close_active(&mut self) -> Next {
        if self.active().document().is_modified() {
            Next::Ask
        } else {
            self.tabs.remove_active();
            Next::Stay
        }
    }

    /// Thoát khi không tab nào còn thay đổi. Nếu còn thì chọn tab đó và trả `Ask`.
    pub fn quit(&mut self) -> Next {
        match self.tabs.first_modified() {
            Some(index) => {
                self.tabs.activate(index);
                Next::Ask
            }
            None => Next::Quit,
        }
    }

    pub fn has_unsaved(&self) -> bool {
        self.tabs.iter().any(|tab| tab.editor().document().is_modified())
    }

    /// Bỏ mọi tab, còn một buffer trống. Dùng khi đổi thư mục, lúc không còn gì chưa lưu.
    pub fn reset(&mut self, editor: Editor) {
        self.tabs = Tabs::new(editor);
        self.pending_select = None;
    }

    pub fn first_modified(&self) -> Option<usize> {
        self.tabs.first_modified()
    }

    /// Mở file vào tab mới, hoặc vào tab đang chọn nếu `replace`. Chọn đoạn nếu có.
    /// Lỗi thì bỏ đoạn chờ, để không áp nhầm cho file sau.
    pub fn open<S: DocumentStore>(&mut self, store: &S, path: &Path, replace: bool) -> Result<(), EditorError> {
        match Editor::open(store, path) {
            Ok(editor) => {
                if replace {
                    self.tabs.replace_active(editor);
                } else {
                    self.tabs.push(editor);
                }
                self.apply_select();
                Ok(())
            }
            Err(error) => {
                self.pending_select = None;
                Err(error)
            }
        }
    }

    /// Chọn đoạn ngay khi tab đã có, hoặc chờ đến khi tab được mở.
    pub fn select_later(&mut self, start: Pos, end: Pos) {
        self.pending_select = Some((start, end));
    }

    pub fn cancel_select(&mut self) {
        self.pending_select = None;
    }

    /// Áp đoạn đang chờ vào tab đang chọn, rồi bỏ nó.
    pub fn apply_select(&mut self) {
        if let Some((start, end)) = self.pending_select.take() {
            let document = self.active_mut().document_mut();
            document.goto(start);
            document.extend_to(end);
        }
    }

    /// Tab `Untitled` mới, hoặc thay chỗ trống đang chọn.
    pub fn new_untitled(&mut self, replace: bool) {
        if replace {
            self.tabs.replace_active(Editor::untitled());
        } else {
            self.tabs.push(Editor::untitled());
        }
    }

    pub fn restore_histories(&mut self, histories: &histories::Histories) {
        histories.restore(&mut self.tabs);
    }

    pub fn keep_histories(&mut self, histories: &mut histories::Histories) -> Option<crate::engine::StoreError> {
        histories.keep(&mut self.tabs)
    }

    pub fn auto_save<S: DocumentStore>(
        &mut self,
        auto: &mut auto_save::AutoSave,
        store: &S,
        now: std::time::Instant,
        all: bool,
    ) -> (Option<std::time::Duration>, Option<(tabs::TabId, EditorError)>) {
        auto.step(&mut self.tabs, store, now, all)
    }

    pub fn save<S: DocumentStore>(&mut self, store: &S, force: bool) -> Result<(), EditorError> {
        self.active_mut().save(store, force)
    }

    pub fn save_as<S: DocumentStore>(&mut self, store: &S, path: std::path::PathBuf, force: bool) -> Result<(), EditorError> {
        self.active_mut().save_as(store, path, force)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed_in(documents: &mut Documents) {
        documents.active_mut().document_mut().insert_char('x');
    }

    #[test]
    fn closing_a_clean_tab_needs_no_question() {
        let mut documents = Documents::new(Editor::untitled());
        assert_eq!(documents.close_active(), Next::Stay);
        assert_eq!(documents.tabs().len(), 1);
    }

    #[test]
    fn closing_a_changed_tab_asks_and_keeps_it() {
        let mut documents = Documents::new(Editor::untitled());
        typed_in(&mut documents);
        assert_eq!(documents.close_active(), Next::Ask);
        assert_eq!(documents.tabs().len(), 1);
    }

    #[test]
    fn quit_selects_the_first_changed_tab_and_asks() {
        let mut documents = Documents::new(Editor::untitled());
        assert_eq!(documents.quit(), Next::Quit);
        typed_in(&mut documents);
        assert_eq!(documents.quit(), Next::Ask);
        assert!(documents.has_unsaved());
    }

    #[test]
    fn reset_drops_every_tab_and_pending_selection() {
        let mut documents = Documents::new(Editor::untitled());
        typed_in(&mut documents);
        documents.select_later(Pos { line: 0, col: 0 }, Pos { line: 0, col: 1 });
        documents.reset(Editor::untitled());
        assert!(!documents.has_unsaved());
        assert_eq!(documents.tabs().len(), 1);
    }

    /// Kho đĩa trong bộ nhớ, chỉ dùng cho test.
    #[derive(Default)]
    struct Memory {
        files: std::cell::RefCell<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>>,
    }

    impl crate::engine::DocumentStore for Memory {
        fn stamp(&self, path: &Path) -> Result<Option<crate::engine::Stamp>, crate::engine::StoreError> {
            if path.ends_with("bad.md") {
                return Err(crate::engine::StoreError::Io(std::io::Error::other("hỏng")));
            }
            Ok(self.files.borrow().get(path).map(|bytes| crate::engine::Stamp {
                device: 0,
                inode: 0,
                len: bytes.len() as u64,
                modified: (0, 0),
            }))
        }

        fn read(&self, path: &Path) -> Result<Vec<u8>, crate::engine::StoreError> {
            Ok(self.files.borrow().get(path).cloned().unwrap_or_default())
        }

        fn write(&self, path: &Path, bytes: &[u8]) -> Result<crate::engine::Stamp, crate::engine::StoreError> {
            self.files.borrow_mut().insert(path.to_path_buf(), bytes.to_vec());
            Ok(crate::engine::Stamp { device: 0, inode: 0, len: bytes.len() as u64, modified: (0, 0) })
        }
    }

    #[test]
    fn open_applies_a_selection_that_was_waiting() {
        let store = Memory::default();
        store.files.borrow_mut().insert("/w/a.md".into(), b"alpha\nbeta\n".to_vec());
        let mut documents = Documents::new(Editor::untitled());
        documents.select_later(Pos { line: 1, col: 0 }, Pos { line: 1, col: 4 });
        documents.open(&store, Path::new("/w/a.md"), false).expect("mở được");
        assert_eq!(documents.active().document().selection(), Some((Pos { line: 1, col: 0 }, Pos { line: 1, col: 4 })));
    }

    #[test]
    fn a_failed_open_drops_the_waiting_selection() {
        let store = Memory::default();
        store.files.borrow_mut().insert("/w/b.md".into(), b"beta\n".to_vec());
        let mut documents = Documents::new(Editor::untitled());
        documents.select_later(Pos { line: 0, col: 0 }, Pos { line: 0, col: 2 });
        assert!(documents.open(&store, Path::new("/w/bad.md"), false).is_err());
        documents.open(&store, Path::new("/w/b.md"), false).expect("mở được");
        assert_eq!(documents.active().document().selection(), None, "đoạn chờ không được áp cho file sau");
    }
}
