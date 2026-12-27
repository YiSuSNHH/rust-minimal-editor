//! Một mục gợi ý, và cách lọc theo chữ đang gõ. Cột tính theo ký tự.

pub mod local;

use crate::document::domain::text::{Pos, is_combining};
use crate::language::domain::TextEdit;

/// Loại của mục, để vẽ nhãn. Loại hiếm gộp vào `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    Function,
    Variable,
    Field,
    Type,
    Module,
    Constant,
    Keyword,
    File,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub id: u64,
    pub label: String,
    /// Kiểu, chữ ký, hoặc nơi được import.
    pub detail: String,
    pub kind: CompletionKind,
    /// Chữ để so với phần đang gõ.
    pub filter: String,
    /// Thứ tự do server đặt.
    pub sort: String,
    pub insert: String,
    /// Đoạn được thay, tính theo văn bản lúc hỏi. `None` là từ đang gõ.
    pub range: Option<(Pos, Pos)>,
    /// Chọn mục này thì thêm cả dòng import.
    pub imports: bool,
    /// Dòng import, khi server đã gửi sẵn. Chưa có thì hỏi thêm lúc chọn.
    pub extra: Vec<TextEdit>,
}

/// Ký tự của một tên. Có `$` vì PHP và JavaScript dùng nó trong tên.
pub fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || is_combining(c)
}

/// Cột đầu của tên nằm ngay trước cột `col`.
pub fn name_start(line: &str, col: usize) -> usize {
    let chars: Vec<char> = line.chars().take(col).collect();
    chars.len() - chars.iter().rev().take_while(|c| is_name(**c)).count()
}

/// Mức khớp của `name` với `typed`, nhỏ hơn là khớp hơn. `None` là không khớp.
/// 0: bằng nhau. 1: cùng phần đầu. 2: cùng phần đầu, khác hoa thường. 3: khớp đầu các từ (`gn` với `goNow`).
/// 4: nằm bên trong tên.
pub fn rank(typed: &str, name: &str) -> Option<u8> {
    if typed == name {
        return Some(0);
    }
    if name.starts_with(typed) {
        return Some(1);
    }
    let lower = |text: &str| text.chars().flat_map(char::to_lowercase).collect::<Vec<char>>();
    let (want, have) = (lower(typed), lower(name));
    if have.starts_with(&want) {
        return Some(2);
    }
    let chars: Vec<char> = name.chars().collect();
    if chars.len() == have.len() && by_words(&want, &have, &chars, 0) {
        return Some(3);
    }
    (want.len() > 1 && have.windows(want.len()).any(|part| part == want)).then_some(4)
}

/// `want` chia được thành các đoạn, mỗi đoạn bắt đầu ở đầu một từ của tên. Chỉ thử ở đầu từ nên không phình ra.
fn by_words(want: &[char], have: &[char], name: &[char], from: usize) -> bool {
    if want.is_empty() {
        return true;
    }
    // Tên và chữ gõ dài bất thường thì bỏ, để không tốn thời gian.
    if want.len() > 32 || name.len() > 128 {
        return false;
    }
    let mut next = from;
    let mut left = want;
    while let Some(first) = left.first() {
        let Some(at) = (next..name.len()).find(|&at| have[at] == *first && starts_word(name, at)) else {
            return false;
        };
        let same = left.iter().zip(&have[at..]).take_while(|(a, b)| a == b).count();
        left = &left[same..];
        next = at + same;
    }
    true
}

fn starts_word(name: &[char], at: usize) -> bool {
    at == 0 || !name[at - 1].is_alphanumeric() || (name[at].is_uppercase() && !name[at - 1].is_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closer_names_rank_first() {
        assert_eq!(rank("push", "push"), Some(0));
        assert_eq!(rank("push", "push_str"), Some(1));
        assert_eq!(rank("hash", "HashMap"), Some(2));
        assert_eq!(rank("ps", "push_str"), Some(3));
        assert_eq!(rank("gn", "goNow"), Some(3));
        assert_eq!(rank("str", "push_string"), Some(3));
        assert_eq!(rank("lement", "HTMLElement"), Some(4));
        assert_eq!(rank("hel", "HTMLHeading"), None, "chữ rời rạc giữa từ không tính");
        assert_eq!(rank("x", "max"), None);
        assert_eq!(rank("", "anything"), Some(1));
    }

    #[test]
    fn a_name_includes_the_dollar_sign_and_stops_at_other_signs() {
        assert_eq!(name_start("echo $to", 8), 5);
        assert_eq!(name_start("$h->go", 6), 4);
        assert_eq!(name_start("a.b", 2), 2);
        assert_eq!(name_start("tổng", 4), 0);
    }
}
