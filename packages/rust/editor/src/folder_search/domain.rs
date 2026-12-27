//! Luật so khớp của tìm trong thư mục: phân biệt hoa thường, nguyên từ, regex.
//! Mọi chế độ đều đi qua một regex, nên vị trí trả về luôn nhất quán.

/// Ba công tắc của ô tìm. Mặc định: không phân biệt hoa thường, không nguyên từ, không regex.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// Một câu tìm đã biên dịch. Regex sai cú pháp thì `new` trả lỗi, không tìm gì.
#[derive(Debug)]
pub struct Matcher {
    pattern: regex::Regex,
}

impl Matcher {
    pub fn new(query: &str, options: SearchOptions) -> Result<Self, String> {
        let body = if options.regex { query.to_string() } else { regex::escape(query) };
        let body = if options.whole_word { format!(r"\b(?:{body})\b") } else { body };
        let source = if options.case_sensitive { body } else { format!("(?i){body}") };
        regex::Regex::new(&source).map(|pattern| Self { pattern }).map_err(|error| error.to_string())
    }

    /// Các đoạn khớp trong một dòng, dạng `(bắt đầu, kết thúc)` theo chỉ số ký tự. Đoạn rỗng bị bỏ.
    pub fn find(&self, line: &str) -> Vec<(usize, usize)> {
        // Đếm tiếp từ kết quả trước, để dòng rất dài có nhiều kết quả không bị đếm lại từ đầu.
        let (mut byte, mut chars) = (0, 0);
        let mut advance = |to: usize| {
            chars += line[byte..to].chars().count();
            byte = to;
            chars
        };
        self.pattern
            .find_iter(line)
            .filter(|found| !found.is_empty())
            .map(|found| (advance(found.start()), advance(found.end())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(query: &str, options: SearchOptions, line: &str) -> Vec<(usize, usize)> {
        Matcher::new(query, options).unwrap().find(line)
    }

    #[test]
    fn plain_text_is_escaped_and_case_folds_by_default() {
        assert_eq!(spans("a.b", SearchOptions::default(), "a.b axb A.B"), [(0, 3), (8, 11)]);
        let exact = SearchOptions { case_sensitive: true, ..Default::default() };
        assert_eq!(spans("a.b", exact, "a.b A.B"), [(0, 3)]);
    }

    #[test]
    fn whole_word_skips_pieces_of_longer_words() {
        let whole = SearchOptions { whole_word: true, ..Default::default() };
        assert_eq!(spans("alpha", whole, "alpha alphabet xalpha alpha_"), [(0, 5)]);
        assert_eq!(spans("việt", whole, "việt tiếng việt"), [(0, 4), (11, 15)]);
    }

    #[test]
    fn regex_mode_uses_the_pattern_and_keeps_char_positions() {
        let regex = SearchOptions { regex: true, ..Default::default() };
        assert_eq!(spans(r"v\w+t", regex, "Việt và vinh"), [(0, 4)]);
        assert_eq!(spans(r"\d+", regex, "ab 12 cđ 345"), [(3, 5), (9, 12)]);
    }

    #[test]
    fn empty_matches_are_dropped() {
        let regex = SearchOptions { regex: true, ..Default::default() };
        assert_eq!(spans("x*", regex, "ab"), Vec::<(usize, usize)>::new());
    }

    #[test]
    fn a_bad_pattern_is_an_error() {
        let regex = SearchOptions { regex: true, ..Default::default() };
        assert!(Matcher::new("(", regex).is_err());
        assert!(Matcher::new("(", SearchOptions::default()).is_ok());
    }
}
