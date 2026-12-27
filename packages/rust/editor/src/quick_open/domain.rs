//! Khớp mờ cho Ctrl+P: các chữ của truy vấn phải xuất hiện theo đúng thứ tự trong đường dẫn,
//! không cần liền nhau. Không phân biệt hoa thường. Khớp liền nhau, khớp ở đầu tên, hoặc sau
//! dấu `/`, `_`, `-`, `.` được cộng điểm; đường dẫn dài bị trừ nhẹ.

/// Điểm khớp, cao hơn là gần hơn. `None` nếu không khớp. Truy vấn rỗng khớp mọi thứ với điểm 0.
pub fn score(query: &str, candidate: &str) -> Option<u32> {
    let query: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Some(0);
    }
    let text: Vec<char> = candidate.chars().flat_map(char::to_lowercase).collect();
    let mut score: u32 = 0;
    let mut next = 0;
    let mut previous_match: Option<usize> = None;
    for (index, &c) in text.iter().enumerate() {
        if next == query.len() {
            break;
        }
        if c != query[next] {
            continue;
        }
        score += 1;
        if previous_match.is_some_and(|p| p + 1 == index) {
            score += 4;
        }
        let at_word_start = index == 0 || matches!(text[index - 1], '/' | '_' | '-' | '.' | ' ');
        if at_word_start {
            score += 3;
        }
        previous_match = Some(index);
        next += 1;
    }
    (next == query.len()).then(|| score.saturating_sub((text.len() / 16) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_must_appear_in_order_but_need_not_be_adjacent() {
        assert!(score("wbr", "service/workbench.rs").is_some());
        assert!(score("rbw", "service/workbench.rs").is_none());
        assert!(score("zz", "a.md").is_none());
    }

    #[test]
    fn case_is_ignored_and_empty_query_matches_everything() {
        assert!(score("README", "docs/readme.md").is_some());
        assert_eq!(score("", "anything"), Some(0));
    }

    #[test]
    fn word_starts_and_runs_rank_higher() {
        let start = score("ba", "src/bar.rs").unwrap();
        let middle = score("ba", "src/xbax.rs").unwrap();
        assert!(start > middle, "{start} vs {middle}");
    }
}
