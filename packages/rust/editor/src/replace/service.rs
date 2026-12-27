//! Các vùng khớp để thay thế. Hàm thuần: không sửa văn bản.

use crate::document::domain::search::{find, line_matches};
use crate::document::domain::text::{Document, Pos};
use crate::notice::domain::Notice;

/// Mọi vùng khớp `query` trong file, từ trên xuống dưới. Mỗi vùng là `(đầu, cuối)`.
pub fn all_matches(document: &Document, query: &str) -> Vec<(Pos, Pos)> {
    let mut ranges = Vec::new();
    for line in 0..document.line_count() {
        for (start, end) in line_matches(document.line(line), query) {
            ranges.push((Pos { line, col: start }, Pos { line, col: end }));
        }
    }
    ranges
}

/// Thay kết quả kế tiếp từ con trỏ. `false` khi không có kết quả nào.
pub fn replace_next(document: &mut Document, query: &str, with: &str) -> bool {
    if query.is_empty() {
        return false;
    }
    let from = document.cursor();
    match find(document, query, from, false) {
        Some(hit) => {
            document.goto(hit.start);
            document.extend_to(hit.end);
            document.insert_paste(with);
            true
        }
        None => false,
    }
}

/// Thay mọi chỗ khớp trong một bước undo. Trả số chỗ đã thay, `0` khi không có chỗ nào.
pub fn replace_everything(document: &mut Document, query: &str, with: &str) -> usize {
    if query.is_empty() {
        return 0;
    }
    let ranges = all_matches(document, query);
    if ranges.is_empty() {
        return 0;
    }
    document.replace_each(&ranges, with)
}

/// Enter trong ô thay: thay chỗ kế tiếp, không có thì báo. Ô tìm trống thì không làm gì.
pub fn replace_one(document: &mut Document, query: &str, with: &str) -> Option<Notice> {
    if document.is_read_only() {
        return Some(Notice::ReadOnly);
    }
    (!query.is_empty() && !replace_next(document, query, with)).then(|| Notice::NoMatch { query: query.into() })
}

/// Thay tất cả thành một bước undo, và báo số chỗ. Ô tìm trống thì không làm gì.
pub fn replace_all(document: &mut Document, query: &str, with: &str) -> Option<Notice> {
    if document.is_read_only() {
        return Some(Notice::ReadOnly);
    }
    if query.is_empty() {
        return None;
    }
    Some(match replace_everything(document, query, with) {
        0 => Notice::NoMatch { query: query.into() },
        count => Notice::Replaced { count },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_next_moves_from_the_cursor_and_reports_no_hit() {
        let mut document = Document::parse("aXa\n");
        assert!(replace_next(&mut document, "a", "b"));
        assert!(!replace_next(&mut document, "zzz", "b"));
        assert!(!replace_next(&mut document, "", "b"));
    }

    #[test]
    fn replace_everything_counts_hits_and_is_zero_without_any() {
        let mut document = Document::parse("aa\nba\n");
        assert_eq!(replace_everything(&mut document, "a", "o"), 3);
        assert_eq!(replace_everything(&mut document, "a", "o"), 0);
        assert_eq!(replace_everything(&mut document, "", "o"), 0);
    }

    #[test]
    fn replacing_in_a_read_only_document_reports_it_and_changes_nothing() {
        let mut doc = Document::parse("cat cat\n");
        doc.set_read_only(true);
        assert!(matches!(replace_one(&mut doc, "cat", "dog"), Some(Notice::ReadOnly)));
        assert!(matches!(replace_all(&mut doc, "cat", "dog"), Some(Notice::ReadOnly)));
        assert_eq!(doc.to_text(), "cat cat\n");
    }
}
