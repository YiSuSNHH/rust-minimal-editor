//! Tự động lưu (ADR 0014): khi nào lưu tab nào. Không đọc đồng hồ: thời gian được đưa vào.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::document::service::editor::EditorError;
use crate::document::service::tabs::{TabId, Tabs};
use crate::engine::DocumentStore;

/// Chờ từ lần sửa cuối tới lúc lưu.
pub const DELAY: Duration = Duration::from_secs(1);

/// Nhịp hỏi lại khi đang ghi ở luồng khác.
const POLL: Duration = Duration::from_millis(20);

#[derive(Default)]
pub struct AutoSave {
    pub on: bool,
    /// Phiên bản văn bản vừa thấy và lúc thấy nó lần đầu.
    waiting: HashMap<TabId, (u64, Instant)>,
    /// Tab lưu không được. Thôi tự lưu tới khi người dùng tự lưu, để không báo lỗi lặp lại.
    stopped: HashSet<TabId>,
}

impl AutoSave {
    /// Lưu các tab đã ngừng sửa đủ lâu, hoặc mọi tab còn thay đổi nếu `all`. Không bao giờ ghi đè thay đổi từ ngoài.
    /// Trả thời gian còn phải chờ và lỗi cuối cùng, kèm tab bị lỗi.
    pub fn step<S: DocumentStore>(
        &mut self,
        tabs: &mut Tabs,
        store: &S,
        now: Instant,
        all: bool,
    ) -> (Option<Duration>, Option<(TabId, EditorError)>) {
        let (mut wait, mut failed) = (None::<Duration>, None);
        // Nhận kết quả ghi nền trước, kể cả khi vừa tắt tự động lưu.
        for tab in tabs.iter_mut().filter(|tab| tab.editor().is_saving()) {
            if let Err(error) = tab.editor_mut().finish_saving(all) {
                self.stopped.insert(tab.id());
                failed = Some((tab.id(), error));
            }
            if tab.editor().is_saving() {
                wait = Some(POLL);
            }
        }
        if !self.on {
            return (wait, failed);
        }
        let open: HashSet<TabId> = tabs.iter().map(|tab| tab.id()).collect();
        self.waiting.retain(|id, _| open.contains(id));
        self.stopped.retain(|id| open.contains(id));
        for tab in tabs.iter_mut() {
            let id = tab.id();
            let editor = tab.editor_mut();
            if editor.is_saving() {
                continue;
            }
            let document = editor.document();
            if !document.is_modified() {
                self.waiting.remove(&id);
                self.stopped.remove(&id);
                continue;
            }
            if editor.path().is_none() || editor.is_picture() || document.is_read_only() || self.stopped.contains(&id) {
                continue;
            }
            let revision = document.revision();
            let seen = self.waiting.entry(id).or_insert((revision, now));
            if seen.0 != revision {
                *seen = (revision, now);
            }
            let left = DELAY.saturating_sub(now.saturating_duration_since(seen.1));
            if !all && !left.is_zero() {
                wait = Some(wait.map_or(left, |wait| wait.min(left)));
                continue;
            }
            self.waiting.remove(&id);
            let saved = if all { editor.save(store, false) } else { editor.save_later(store) };
            if editor.is_saving() {
                wait = Some(POLL);
            }
            if let Err(error) = saved {
                self.stopped.insert(id);
                failed = Some((id, error));
            }
        }
        (wait, failed)
    }
}
