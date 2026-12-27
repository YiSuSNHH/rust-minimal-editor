//! Tìm chuỗi một dòng. Vị trí là chỉ số ký tự, khớp với `Pos`.

use crate::document::domain::text::{Document, Pos};

/// Kết quả khớp, không vượt qua cuối dòng.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub start: Pos,
    pub end: Pos,
}

/// Tìm kết quả kế tiếp từ `from`, quay vòng về đầu văn bản.
///
/// `strict` bỏ qua kết quả đứng ngay tại `from`, dùng cho Enter tới kết quả kế.
/// Chuỗi rỗng không có kết quả. Phân biệt hoa thường.
pub fn find(doc: &Document, query: &str, from: Pos, strict: bool) -> Option<Match> {
    if query.is_empty() {
        return None;
    }
    find_by(doc, |line| line_matches(line, query), from, strict)
}

/// Như `find`, nhưng `hits` quyết định một dòng khớp ở đâu. Dùng cho ô tìm có công tắc (hoa thường, nguyên từ, regex).
pub fn find_by(doc: &Document, hits: impl Fn(&str) -> Vec<(usize, usize)>, from: Pos, strict: bool) -> Option<Match> {
    let count = doc.line_count();
    for step in 0..=count {
        let index = (from.line + step) % count;
        let line = doc.line(index);
        let found = hits(line).into_iter().find(|&(start, _)| {
            if step == 0 {
                start > from.col || (!strict && start == from.col)
            } else {
                true
            }
        });
        if let Some((start, end)) = found {
            return Some(Match {
                start: Pos { line: index, col: start },
                end: Pos { line: index, col: end },
            });
        }
    }
    None
}

/// Các đoạn khớp trong một dòng, dạng `(bắt đầu, kết thúc)` theo chỉ số ký tự.
pub fn line_matches(line: &str, query: &str) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let query_len = query.chars().count();
    line.match_indices(query)
        .map(|(byte, _)| {
            let start = line[..byte].chars().count();
            (start, start + query_len)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_next_and_wraps() {
        let doc = Document::parse("ab ab\nxab");
        let first = find(&doc, "ab", Pos::default(), false).unwrap();
        assert_eq!(first.start, Pos { line: 0, col: 0 });
        let second = find(&doc, "ab", first.start, true).unwrap();
        assert_eq!(second.start, Pos { line: 0, col: 3 });
        let third = find(&doc, "ab", second.start, true).unwrap();
        assert_eq!(third.start, Pos { line: 1, col: 1 });
        let wrapped = find(&doc, "ab", third.start, true).unwrap();
        assert_eq!(wrapped.start, Pos { line: 0, col: 0 });
        assert_eq!(find(&doc, "zz", Pos::default(), false), None);
        assert_eq!(find(&doc, "", Pos::default(), false), None);
    }

    #[test]
    fn a_custom_matcher_decides_where_a_line_matches() {
        let doc = Document::parse("Alpha alpha\nALPHA");
        let only_lower = |line: &str| line_matches(line, "alpha").into_iter().filter(|&(s, _)| s > 0).collect();
        let hit = find_by(&doc, only_lower, Pos::default(), false).unwrap();
        assert_eq!(hit.start, Pos { line: 0, col: 6 });
    }

    #[test]
    fn counts_characters_not_bytes() {
        assert_eq!(line_matches("việt việt", "việt"), vec![(0, 4), (5, 9)]);
    }
}
