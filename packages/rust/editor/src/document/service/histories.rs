//! Cất và lấy lại lịch sử hoàn tác của các tab (ADR 0014).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::document::domain::history::{HISTORY_LIMIT, keeps_history};
use crate::document::service::editor::Editor;
use crate::document::service::tabs::{TabId, Tabs};
use crate::engine::{HistoryStore, StoreError};

#[derive(Default)]
pub struct Histories {
    pub store: Option<Box<dyn HistoryStore>>,
    pub on: bool,
    /// Phiên bản và đường dẫn đã cất lần cuối của mỗi tab.
    kept: HashMap<TabId, (u64, PathBuf)>,
    /// Lần cất trước bị lỗi. Chỉ báo lần đầu.
    failed: bool,
}

/// Đường dẫn của file được phép cất lịch sử.
fn allowed(editor: &Editor) -> Option<&Path> {
    let path = editor.path().filter(|path| keeps_history(path))?;
    (!editor.is_picture() && !editor.document().is_read_only()).then_some(path)
}

impl Histories {
    /// Cho các tab vừa mở lấy lại lịch sử. Tab đã sửa hoặc đã có lịch sử thì không đổi.
    pub fn restore(&self, tabs: &mut Tabs) {
        let Some(store) = self.store.as_ref().filter(|_| self.on) else {
            return;
        };
        for tab in tabs.iter_mut() {
            let editor = tab.editor_mut();
            if editor.document().revision() != 0 {
                continue;
            }
            let Some(history) = allowed(editor).and_then(|path| store.load(path, &editor.document().to_text())) else {
                continue;
            };
            editor.document_mut().restore_history(history);
        }
    }

    /// Cất lịch sử của các tab vừa được lưu. Tab còn thay đổi chưa lưu thì chờ, vì lịch sử phải khớp với file trên đĩa.
    pub fn keep(&mut self, tabs: &mut Tabs) -> Option<StoreError> {
        let store = self.store.as_ref().filter(|_| self.on)?;
        let open: HashSet<TabId> = tabs.iter().map(|tab| tab.id()).collect();
        self.kept.retain(|id, _| open.contains(id));
        let mut error = None;
        for tab in tabs.iter_mut() {
            let id = tab.id();
            let editor = tab.editor_mut();
            let Some(path) = allowed(editor).filter(|_| !editor.document().is_modified()) else {
                continue;
            };
            let revision = editor.document().revision();
            let same = match self.kept.get(&id) {
                Some((kept, at)) => *kept == revision && at == path,
                None => revision == 0,
            };
            if same && self.kept.contains_key(&id) {
                continue;
            }
            let path = path.to_path_buf();
            if !same {
                let text = editor.take_saved_text();
                error = store.save(&path, text, editor.document().history(HISTORY_LIMIT)).err().or(error);
            }
            self.kept.insert(id, (revision, path));
        }
        match error {
            Some(error) => (!std::mem::replace(&mut self.failed, true)).then_some(error),
            None => None,
        }
    }
}
