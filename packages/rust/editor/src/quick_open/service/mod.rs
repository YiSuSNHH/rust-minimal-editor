//! Xếp hạng file cho Ctrl+P. Hàm thuần: nhận danh sách đã quét, không đọc đĩa.

pub mod index;

use std::path::{Path, PathBuf};

use crate::quick_open::domain::score;
use crate::quick_open::service::index::FileIndex;

/// Số kết quả Ctrl+P hiện tối đa.
pub const QUICK_RESULTS: usize = 50;

/// Các file khớp `query`, tốt nhất trước, tối đa `QUICK_RESULTS`. Đường dẫn là đầy đủ.
pub fn ranked(index: Option<&FileIndex>, query: &str) -> Vec<PathBuf> {
    let Some(index) = index else {
        return Vec::new();
    };
    let root: &Path = index.root();
    let mut scored: Vec<(u32, &PathBuf)> = index
        .files()
        .iter()
        .filter_map(|file| {
            let relative = file.strip_prefix(root).unwrap_or(file).to_string_lossy();
            score(query, &relative).map(|points| (points, file))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.into_iter().take(QUICK_RESULTS).map(|(_, file)| file.clone()).collect()
}

/// Ô Ctrl+P sau một lần gõ, lùi hoặc tiến. Hàm thuần: không mở file, không đụng overlay.
/// `count` là số kết quả hiện tại của `query` mới.
pub fn next_state(mut query: String, selected: usize, edit: &QuickEdit, count: impl Fn(&str) -> usize) -> (String, usize) {
    match edit {
        QuickEdit::Type(text) => {
            query.extend(text.chars().filter(|c| !c.is_control()));
            (query, 0)
        }
        QuickEdit::Backspace => {
            query.pop();
            (query, 0)
        }
        QuickEdit::Up => (query, selected.saturating_sub(1)),
        QuickEdit::Down => {
            let total = count(&query);
            let next = if total > 0 { (selected + 1).min(total - 1) } else { selected };
            (query, next)
        }
    }
}

/// Các thao tác làm đổi trạng thái ô Ctrl+P mà không mở file hay đóng ô.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickEdit {
    Type(String),
    Backspace,
    Up,
    Down,
}

#[cfg(test)]
mod state_tests {
    use super::*;

    #[test]
    fn typing_resets_the_selection_and_drops_control_characters() {
        let (query, selected) = next_state("ab".into(), 5, &QuickEdit::Type("c\u{7}d".into()), |_| 9);
        assert_eq!((query.as_str(), selected), ("abcd", 0));
    }

    #[test]
    fn down_stops_at_the_last_result_and_does_nothing_without_results() {
        let (_, selected) = next_state(String::new(), 1, &QuickEdit::Down, |_| 3);
        assert_eq!(selected, 2);
        let (_, selected) = next_state(String::new(), 0, &QuickEdit::Down, |_| 3);
        assert_eq!(selected, 1);
        let (_, selected) = next_state(String::new(), 0, &QuickEdit::Down, |_| 0);
        assert_eq!(selected, 0);
    }

    #[test]
    fn up_stops_at_zero_and_backspace_resets_selection() {
        let (_, selected) = next_state(String::new(), 0, &QuickEdit::Up, |_| 3);
        assert_eq!(selected, 0);
        let (query, selected) = next_state("ab".into(), 4, &QuickEdit::Backspace, |_| 3);
        assert_eq!((query.as_str(), selected), ("a", 0));
    }
}
