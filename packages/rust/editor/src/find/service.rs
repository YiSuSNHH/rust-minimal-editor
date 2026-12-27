//! Tìm kết quả kế tiếp trong file. Hàm thuần: không đổi con trỏ, chỉ trả vị trí.

use crate::document::domain::search::find_by;
use crate::folder_search::domain::{Matcher, SearchOptions};
use crate::document::domain::text::{Document, MAX_CARETS, Pos};
use crate::notice::domain::Notice;

/// Đưa con trỏ tới kết quả kế tiếp. Không có kết quả thì giữ con trỏ và trả thông báo.
/// Regex sai cú pháp thì báo lỗi và không đổi con trỏ.
pub fn jump(document: &mut Document, query: &str, options: SearchOptions, from: Pos, strict: bool) -> Option<Notice> {
    if query.is_empty() {
        return None;
    }
    let matcher = match Matcher::new(query, options) {
        Ok(matcher) => matcher,
        Err(error) => return Some(Notice::Failed(error)),
    };
    match next_hit(document, &matcher, from, strict) {
        Some(start) => {
            document.goto(start);
            None
        }
        None => Some(Notice::NoMatch { query: query.into() }),
    }
}

/// Chọn mọi kết quả của `query` thành các con trỏ (ADR 0024). Không có kết quả thì báo và giữ nguyên.
/// Nhiều hơn `MAX_CARETS` thì chỉ chọn chừng đó kết quả đầu và báo tổng số, để không ai tưởng đã sửa hết.
pub fn select_all(document: &mut Document, query: &str, options: SearchOptions) -> Option<Notice> {
    if query.is_empty() {
        return None;
    }
    let matcher = match Matcher::new(query, options) {
        Ok(matcher) => matcher,
        Err(error) => return Some(Notice::Failed(error)),
    };
    let mut ranges = Vec::new();
    for line in 0..document.line_count() {
        for (start, end) in matcher.find(document.line(line)) {
            ranges.push((Pos { line, col: start }, Pos { line, col: end }));
        }
    }
    if ranges.is_empty() {
        return Some(Notice::NoMatch { query: query.into() });
    }
    let total = ranges.len();
    ranges.truncate(MAX_CARETS);
    document.select_ranges(&ranges);
    (total > MAX_CARETS).then_some(Notice::MatchesLimited { selected: MAX_CARETS, total })
}

/// Vị trí bắt đầu của kết quả kế tiếp từ `from`. `None` khi không có kết quả.
pub fn next_hit(document: &Document, matcher: &Matcher, from: Pos, strict: bool) -> Option<Pos> {
    find_by(document, |line| matcher.find(line), from, strict).map(|hit| hit.start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder_search::domain::SearchOptions;

    #[test]
    fn options_change_which_text_is_found_and_a_bad_regex_moves_nothing() {
        let mut doc = Document::parse("Alpha alpha ALPHA");
        let sensitive = SearchOptions { case_sensitive: true, ..Default::default() };
        assert!(jump(&mut doc, "alpha", sensitive, Pos::default(), false).is_none());
        assert_eq!(doc.cursor(), Pos { line: 0, col: 6 });
        let regex = SearchOptions { regex: true, ..Default::default() };
        assert!(matches!(jump(&mut doc, "(", regex, Pos::default(), false), Some(Notice::Failed(_))));
        assert_eq!(doc.cursor(), Pos { line: 0, col: 6 });
    }

    #[test]
    fn select_all_past_the_limit_says_how_many_were_left_out() {
        let mut document = Document::parse(&"beta\n".repeat(MAX_CARETS + 1));
        let notice = select_all(&mut document, "beta", SearchOptions::default());
        assert!(matches!(notice, Some(Notice::MatchesLimited { selected: MAX_CARETS, total }) if total == MAX_CARETS + 1));
        assert_eq!(document.extra_carets().len() + 1, MAX_CARETS);
        let mut document = Document::parse(&"beta\n".repeat(MAX_CARETS));
        assert!(select_all(&mut document, "beta", SearchOptions::default()).is_none(), "vừa đủ thì không báo");
    }
}
