//! Ô tìm trong thư mục: chữ đang gõ, lượt tìm đang chạy và dòng đang chọn.
//! Đổi chữ hoặc đổi phân biệt hoa thường thì kết quả cũ bị bỏ.

use std::path::PathBuf;

use crate::folder_search::domain::SearchOptions;
use super::{ProjectMatch, ProjectSearch};

#[derive(Debug, Default)]
pub struct QueryBox {
    query: String,
    /// Đang chọn tất cả (Ctrl+A). Gõ, dán hoặc Backspace sẽ thay toàn bộ chữ.
    all: bool,
    options: SearchOptions,
    search: Option<ProjectSearch>,
    selected: usize,
}

impl QueryBox {
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn is_all_selected(&self) -> bool {
        self.all
    }

    pub fn options(&self) -> SearchOptions {
        self.options
    }

    pub fn case_sensitive(&self) -> bool {
        self.options.case_sensitive
    }

    pub fn whole_word(&self) -> bool {
        self.options.whole_word
    }

    pub fn regex(&self) -> bool {
        self.options.regex
    }

    pub fn search(&self) -> Option<&ProjectSearch> {
        self.search.as_ref()
    }

    pub fn search_mut(&mut self) -> Option<&mut ProjectSearch> {
        self.search.as_mut()
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    fn drop_results(&mut self) {
        self.search = None;
        self.selected = 0;
    }

    /// Xóa chữ và kết quả khi đổi thư mục. Các công tắc (hoa thường, nguyên từ, regex) được giữ.
    pub fn clear(&mut self) {
        self.query.clear();
        self.all = false;
        self.drop_results();
    }

    pub fn toggle_case(&mut self) {
        self.options.case_sensitive = !self.options.case_sensitive;
        self.drop_results();
    }

    pub fn toggle_whole_word(&mut self) {
        self.options.whole_word = !self.options.whole_word;
        self.drop_results();
    }

    pub fn toggle_regex(&mut self) {
        self.options.regex = !self.options.regex;
        self.drop_results();
    }

    /// Điền sẵn chữ, giữ kết quả đang có.
    pub fn prefill(&mut self, text: String) {
        self.query = text;
    }

    /// Bỏ trạng thái chọn tất cả. Phím nào tới ô cũng làm việc này.
    pub fn take_all(&mut self) -> bool {
        std::mem::take(&mut self.all)
    }

    /// Gõ hoặc dán. Ký tự điều khiển bị bỏ. `replace` thì thay toàn bộ chữ.
    pub fn insert(&mut self, text: &str, replace: bool) {
        if replace {
            self.query.clear();
        }
        self.query.extend(text.chars().filter(|c| !c.is_control()));
        self.drop_results();
    }

    pub fn backspace(&mut self, all: bool) {
        if all {
            self.query.clear();
        } else {
            self.query.pop();
        }
        self.drop_results();
    }

    pub fn select_all(&mut self) {
        self.all = !self.query.is_empty();
    }

    pub fn copy(&self) -> Option<String> {
        (!self.query.is_empty()).then(|| self.query.clone())
    }

    pub fn cut(&mut self) -> Option<String> {
        if self.query.is_empty() {
            return None;
        }
        let text = std::mem::take(&mut self.query);
        self.all = false;
        self.drop_results();
        Some(text)
    }

    pub fn up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn down(&mut self) {
        let count = self.search.as_ref().map_or(0, |s| s.results().len());
        self.selected = (self.selected + 1).min(count.saturating_sub(1));
    }

    pub fn result(&self, index: usize) -> Option<ProjectMatch> {
        self.search.as_ref().and_then(|s| s.results().get(index)).cloned()
    }

    /// Enter lần đầu chạy tìm và trả `None`. Lần sau với cùng chữ trả kết quả đang chọn.
    pub fn enter(&mut self, root: PathBuf) -> Option<ProjectMatch> {
        if self.search.as_ref().is_some_and(|s| s.query() == self.query) {
            return self.result(self.selected);
        }
        if !self.query.is_empty() {
            self.search = Some(ProjectSearch::new(root, &self.query, self.options));
            self.selected = 0;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_over_a_selection_replaces_it_and_drops_results() {
        let mut query = QueryBox::default();
        query.insert("abc", false);
        assert!(query.enter(PathBuf::from("/w")).is_none());
        assert!(query.search().is_some());
        query.select_all();
        let all = query.take_all();
        query.insert("x\n", all);
        assert_eq!(query.query(), "x");
        assert!(query.search().is_none());
    }

    #[test]
    fn cut_and_copy_of_an_empty_box_do_nothing() {
        let mut query = QueryBox::default();
        assert_eq!(query.copy(), None);
        assert_eq!(query.cut(), None);
    }
}
