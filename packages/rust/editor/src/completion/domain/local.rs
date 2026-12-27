//! Gợi ý app tự biết, không cần server: từ khóa, tên có sẵn của ngôn ngữ, và các tên trong file (ADR 0027).

use std::collections::BTreeSet;

use super::{Completion, CompletionKind, is_name, name_start, rank};
use crate::document::domain::text::{Document, Pos};
use crate::language::domain::Family;

/// Mã của các mục này không có ở server, nên không bao giờ được hỏi lại.
const ID: u64 = u64::MAX;

/// Tìm tên trong chừng này dòng trên và dưới con trỏ, để file lớn không làm chậm việc gõ.
const NEAR: usize = 2_000;

/// Hàm và class có sẵn của một ngôn ngữ, do app nạp.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub functions: Vec<String>,
    pub classes: Vec<String>,
}

const PHP: &str = "abstract array as bool break case catch class clone const continue declare default do echo else \
    elseif empty enum exit extends false final finally float fn for foreach function global goto if implements include \
    include_once instanceof insteadof int interface isset iterable list match mixed namespace never new null object \
    parent print private protected public readonly require require_once return self static string switch throw trait \
    true try unset use void while yield";
const RUST: &str = "as async await bool break char const continue crate dyn else enum extern f32 f64 false fn for i16 \
    i32 i64 i8 if impl in isize let loop match mod move mut pub ref return Self self static str struct super trait \
    true type u16 u32 u64 u8 unsafe use usize where while Box Err None Ok Option Result Some String Vec println format";
const TYPESCRIPT: &str = "abstract any as async await boolean break case catch class const constructor continue \
    debugger declare default delete do else enum export extends false finally for from function get if implements \
    import in infer instanceof interface keyof let namespace never new null number object of private protected public \
    readonly return satisfies set static string super switch this throw true try type typeof undefined unknown var \
    void while yield Array Date Error JSON Map Math Number Object Promise Record RegExp Set String console document window";

fn keywords(family: Family) -> impl Iterator<Item = &'static str> {
    match family {
        Family::Php => PHP,
        Family::Rust => RUST,
        Family::TypeScript => TYPESCRIPT,
    }
    .split_whitespace()
}

/// Các tên khớp chữ đang gõ trước `cursor`. `alone`: không có server, nên thêm từ khóa của mọi ngôn ngữ và tên trong file.
/// Có server thì chỉ PHP cần bù, vì phpactor thiếu phần lớn tên có sẵn.
pub fn local(family: Family, names: &Names, document: &Document, cursor: Pos, alone: bool) -> Vec<Completion> {
    if !alone && family != Family::Php {
        return Vec::new();
    }
    let line = document.line(cursor.line);
    let start = name_start(line, cursor.col);
    let before: String = line.chars().take(start).collect();
    let typed: String = line.chars().skip(start).take(cursor.col - start).collect();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut items: Vec<Completion> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut push = |name: &str, kind, insert: Option<String>, detail: &str, order: &str| {
        // Chữ nằm giữa tên (mức 4) thì quá xa với một danh sách dài như thế này.
        if rank(&typed, name).is_some_and(|rank| rank < 4) && seen.insert(name.to_string()) {
            items.push(Completion {
                id: ID,
                label: name.into(),
                detail: detail.into(),
                kind,
                filter: name.into(),
                // Sau các mục của server.
                sort: format!("~{order}{name}"),
                insert: insert.unwrap_or_else(|| name.into()),
                range: None,
                imports: false,
                extra: Vec::new(),
            });
        }
    };
    let member = before.ends_with("->") || before.ends_with("::") || before.ends_with('.');
    let word = before.trim_end_matches([' ', '(']).rsplit(|c: char| !is_name(c)).next().unwrap_or("");
    // Đang đặt tên mới thì không có gì để gợi ý.
    let naming = matches!(word, "function" | "class" | "interface" | "trait" | "enum" | "namespace" | "const" | "fn" | "struct" | "let" | "mod");
    if naming {
        return items;
    }
    let only_class = matches!(word, "new" | "extends" | "implements" | "instanceof" | "catch");
    if !member && !typed.starts_with('$') && !before.ends_with('\\') {
        if !only_class {
            // Từ khóa ngắn đứng trước: gõ `ne` thì cần `new` hơn `never`.
            keywords(family).for_each(|name| push(name, CompletionKind::Keyword, None, "", &format!("0{:02}", name.len())));
        }
        if family == Family::Php {
            // Trong namespace, tên class không có `\` là class của namespace đó.
            let inside = (0..document.line_count().min(200)).any(|at| document.line(at).trim_start().starts_with("namespace "));
            for name in &names.classes {
                push(name, CompletionKind::Type, inside.then(|| format!("\\{name}")), "PHP", "2");
            }
            if !only_class {
                names.functions.iter().for_each(|name| push(name, CompletionKind::Function, None, "PHP", "3"));
            }
        }
    }
    if alone {
        let last = (cursor.line + NEAR).min(document.line_count());
        for at in cursor.line.saturating_sub(NEAR)..last {
            let text = document.line(at);
            // Dòng quá dài thường là file đã nén, không phải mã để đọc.
            if text.len() > 2_000 {
                continue;
            }
            let mut col = 0;
            for name in text.split(|c| !is_name(c)) {
                let here = at == cursor.line && col == start;
                col += name.chars().count() + 1;
                let first = name.chars().next();
                if here || name.len() < 3 || first.is_none_or(char::is_numeric) || (member && first == Some('$')) {
                    continue;
                }
                let kind = if name.starts_with('$') { CompletionKind::Variable } else { CompletionKind::Other };
                push(name, kind, None, "", "1");
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(family: Family, text: &str, alone: bool) -> Vec<String> {
        let names = Names {
            functions: vec!["ltrim".into(), "strlen".into()],
            classes: vec!["OverflowException".into(), "PDO".into()],
        };
        let mut document = Document::parse(&text.replace('|', ""));
        let before = &text[..text.find('|').unwrap()];
        let cursor = Pos { line: before.matches('\n').count(), col: before.rsplit('\n').next().unwrap().chars().count() };
        document.goto(cursor);
        local(family, &names, &document, cursor, alone).into_iter().map(|item| item.insert).collect()
    }

    #[test]
    fn a_throw_statement_is_offered_word_by_word_without_a_server() {
        for alone in [true, false] {
            assert_eq!(offered(Family::Php, "<?php\nthr|", alone), ["throw"]);
            assert_eq!(offered(Family::Php, "<?php\nthrow ne|", alone), ["never", "new"]);
            assert_eq!(offered(Family::Php, "<?php\nthrow new over|", alone), ["OverflowException"]);
            assert_eq!(offered(Family::Php, "<?php\nnamespace A;\nthrow new Over|", alone), ["\\OverflowException"]);
        }
    }

    #[test]
    fn php_names_are_offered_only_where_a_free_name_can_stand() {
        assert_eq!(offered(Family::Php, "echo ltr|", false), ["ltrim"]);
        assert_eq!(offered(Family::Php, "new str|", false), [""; 0], "sau new chỉ có class");
        for text in ["$h->ltr|", "H::ltr|", "$ltr|", "function ltr|", "echo |"] {
            assert!(offered(Family::Php, text, true).is_empty(), "{text}");
        }
    }

    #[test]
    fn names_in_the_file_are_offered_only_without_a_server() {
        let text = "$total = 1;\n$h->goNow();\n$h->go|\n";
        assert_eq!(offered(Family::Php, text, true), ["goNow"]);
        assert!(offered(Family::Php, text, false).is_empty());
        assert_eq!(offered(Family::Php, "$total = 1;\n$to|", true), ["$total"]);
        assert_eq!(offered(Family::Rust, "fn helper_one() {}\nhel|", true), ["helper_one"]);
        assert!(offered(Family::Rust, "fn helper_one() {}\nhel|", false).is_empty());
        assert!(offered(Family::TypeScript, "foob|", true).is_empty(), "chữ đang gõ không tự gợi ý chính nó");
    }
}
