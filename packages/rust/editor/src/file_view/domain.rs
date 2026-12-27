//! Quy tắc hiển thị văn bản: tô màu cú pháp theo ngôn ngữ và thụt lề theo file.

use std::path::Path;



#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Plain,
    Markdown,
    /// `//` và `/* */` trong một dòng, dùng cho các ngôn ngữ kiểu C.
    CLike,
    /// `#` tới cuối dòng, dùng cho shell, Python, TOML, Makefile.
    Hash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Plain,
    Keyword,
    Str,
    Comment,
    Number,
    Func,
    Type,
    Heading,
    Code,
}

const KEYWORDS: &[&str] = &[
    "fn", "let", "mut", "const", "pub", "struct", "enum", "impl", "trait", "use", "mod", "crate",
    "self", "super", "return", "if", "else", "match", "for", "while", "loop", "in", "break",
    "continue", "async", "await", "where", "as", "type", "static", "unsafe", "move", "ref", "dyn",
    "function", "var", "class", "import", "export", "from", "default", "new", "this", "extends",
    "implements", "interface", "private", "public", "protected", "readonly", "typeof",
    "instanceof", "try", "catch", "finally", "throw", "def", "lambda", "pass", "with", "yield",
    "global", "nonlocal", "is", "not", "and", "or", "elif", "raise", "del", "assert", "then", "fi",
    "do", "done", "case", "esac", "echo", "local", "namespace", "require", "include", "foreach",
    "ifeq", "endif", "package", "func", "switch",
];

/// Hằng: tô như số để khớp theme.
const CONSTANTS: &[&str] = &["true", "false", "null", "nil", "None", "True", "False", "undefined"];

/// Từ đứng trước tên hàm khi khai báo.
const FUNCTION_INTRO: &[&str] = &["fn", "function", "def", "func"];

/// Cách xem một tab. `Text` là vùng soạn thảo. `Preview` chỉ đọc: Markdown đã render, ảnh, SVG.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewKind {
    #[default]
    Text,
    Preview,
}

/// File ảnh theo đuôi. Nội dung của nó là nhị phân, chỉ xem được bằng `Preview`.
pub fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["png", "jpg", "jpeg", "gif", "webp", "bmp"].iter().any(|known| ext.eq_ignore_ascii_case(known))
    })
}

/// Các cách xem có sẵn cho một file, theo đuôi. File không có tên hoặc đuôi lạ thì chỉ có `Text`.
pub fn views_for(path: Option<&Path>) -> &'static [ViewKind] {
    let Some(name) = path.and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase()) else {
        return &[ViewKind::Text];
    };
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    match ext {
        "md" | "markdown" | "svg" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => &[ViewKind::Text, ViewKind::Preview],
        _ => &[ViewKind::Text],
    }
}

pub fn lang_for(path: Option<&Path>) -> Lang {
    let Some(name) = path.and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase()) else {
        return Lang::Plain;
    };
    if name == "makefile" || name == "gnumakefile" || name == "dockerfile" {
        return Lang::Hash;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    match ext {
        "mk" => Lang::Hash,
        "md" | "markdown" => Lang::Markdown,
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "c" | "h" | "cc" | "cpp" | "hpp"
        | "go" | "java" | "php" | "css" | "swift" | "kt" | "json" => Lang::CLike,
        "py" | "sh" | "bash" | "zsh" | "toml" | "yaml" | "yml" | "rb" | "conf" => Lang::Hash,
        _ => Lang::Plain,
    }
}

/// Cách bình luận của một loại file. Thiếu thì Ctrl+/ không làm gì, để không làm hỏng file (ví dụ JSON).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Comment {
    /// Tiền tố tới cuối dòng, ví dụ `//` hoặc `#`.
    Line(String),
    /// Cặp mở và đóng quanh đoạn chọn, ví dụ `/* */`.
    Block(String, String),
    None,
}

/// Một ngôn ngữ, đọc từ entity `language` trong registry của app. Chuỗi rỗng nghĩa là không có.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Language {
    pub id: String,
    /// Đuôi không kèm dấu chấm, ví dụ `rs`.
    pub extensions: Vec<String>,
    /// Tên file đầy đủ, không phân biệt hoa thường, ví dụ `Makefile`.
    pub file_names: Vec<String>,
    pub line_comment: String,
    pub block_open: String,
    pub block_close: String,
    /// Họ ngôn ngữ của server, ví dụ `rust`. Rỗng là không có server.
    pub family: String,
}

impl Language {
    /// Cách bình luận: dòng nếu có, không thì khối nếu đủ cặp, không thì không có.
    pub fn comment(&self) -> Comment {
        if !self.line_comment.is_empty() {
            Comment::Line(self.line_comment.clone())
        } else if !self.block_open.is_empty() && !self.block_close.is_empty() {
            Comment::Block(self.block_open.clone(), self.block_close.clone())
        } else {
            Comment::None
        }
    }
}

/// Bảng ngôn ngữ đã đọc từ registry. Tên file thắng đuôi, rồi đến thứ tự trong bảng.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanguageTable {
    list: Vec<Language>,
}

impl LanguageTable {
    pub fn new(list: Vec<Language>) -> Self {
        Self { list }
    }

    pub fn identify(&self, path: &Path) -> Option<&Language> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        let ext = name.rsplit_once('.').map(|(_, ext)| ext.to_string());
        self.list
            .iter()
            .find(|language| language.file_names.iter().any(|file| file.to_lowercase() == name))
            .or_else(|| {
                let ext = ext?;
                self.list.iter().find(|language| language.extensions.contains(&ext))
            })
    }
}

/// Cách bình luận của một file theo bảng. Không xác định thì không bình luận.
pub fn comment_for(table: &LanguageTable, path: Option<&Path>) -> Comment {
    path.and_then(|path| table.identify(path)).map_or(Comment::None, Language::comment)
}

/// Một `Tok` cho mỗi ký tự của `text`.
pub fn tokenize(lang: Lang, text: &str) -> Vec<Tok> {
    let chars: Vec<char> = text.chars().collect();
    match lang {
        Lang::Plain => vec![Tok::Plain; chars.len()],
        Lang::Markdown => tokenize_markdown(&chars),
        Lang::CLike => tokenize_code(&chars, false),
        Lang::Hash => tokenize_code(&chars, true),
    }
}

fn tokenize_markdown(chars: &[char]) -> Vec<Tok> {
    let mut out = vec![Tok::Plain; chars.len()];
    let trimmed = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(chars.len());
    let rest = &chars[trimmed..];
    if rest.first() == Some(&'#') && rest.iter().take_while(|c| **c == '#').count() <= 6 {
        out.fill(Tok::Heading);
        return out;
    }
    if rest.starts_with(&['`', '`', '`']) || rest.starts_with(&['~', '~', '~']) {
        out.fill(Tok::Code);
        return out;
    }
    // Đoạn `code` trong dòng.
    let mut open: Option<usize> = None;
    for (index, c) in chars.iter().enumerate() {
        if *c == '`' {
            match open.take() {
                Some(start) => fill(&mut out, start, index + 1, Tok::Code),
                None => open = Some(index),
            }
        }
    }
    out
}

fn tokenize_code(chars: &[char], hash_comments: bool) -> Vec<Tok> {
    let n = chars.len();
    let mut out = vec![Tok::Plain; n];
    let mut i = 0;
    let mut previous = String::new();
    while i < n {
        let c = chars[i];
        let comment_end = if (hash_comments && c == '#')
            || (!hash_comments && c == '/' && chars.get(i + 1) == Some(&'/'))
        {
            Some(n)
        } else if !hash_comments && c == '/' && chars.get(i + 1) == Some(&'*') {
            Some(block_comment_end(chars, i + 2))
        } else {
            None
        };
        if let Some(end) = comment_end {
            fill(&mut out, i, end, Tok::Comment);
            i = end;
            previous.clear();
            continue;
        }
        if c == '"' || c == '\'' || (c == '`' && !hash_comments) {
            let mut j = i + 1;
            while j < n && chars[j] != c {
                if chars[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = (j + 1).min(n);
            fill(&mut out, i, end, Tok::Str);
            i = end;
            previous.clear();
            continue;
        }
        if c.is_ascii_digit() && (i == 0 || !is_ident(chars[i - 1])) {
            let mut j = i;
            while j < n && (is_ident(chars[j]) || chars[j] == '.') {
                j += 1;
            }
            fill(&mut out, i, j, Tok::Number);
            i = j;
            previous.clear();
            continue;
        }
        if is_ident_start(c) {
            let mut j = i;
            while j < n && is_ident(chars[j]) {
                j += 1;
            }
            let word: String = chars[i..j].iter().collect();
            let next = chars[j..].iter().find(|c| !c.is_whitespace());
            let tok = if KEYWORDS.contains(&word.as_str()) {
                Tok::Keyword
            } else if CONSTANTS.contains(&word.as_str()) {
                Tok::Number
            } else if FUNCTION_INTRO.contains(&previous.as_str()) || next == Some(&'(') {
                Tok::Func
            } else if c.is_uppercase() {
                Tok::Type
            } else {
                Tok::Plain
            };
            fill(&mut out, i, j, tok);
            previous = word;
            i = j;
            continue;
        }
        if !c.is_whitespace() {
            previous.clear();
        }
        i += 1;
    }
    out
}

/// Vị trí sau `*/` nếu có trong dòng, không thì tới cuối dòng.
fn block_comment_end(chars: &[char], from: usize) -> usize {
    let mut j = from;
    while j + 1 < chars.len() {
        if chars[j] == '*' && chars[j + 1] == '/' {
            return j + 2;
        }
        j += 1;
    }
    chars.len()
}

fn fill(out: &mut [Tok], from: usize, to: usize, tok: Tok) {
    let to = to.min(out.len());
    for slot in &mut out[from.min(to)..to] {
        *slot = tok;
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Chuỗi thụt lề. Makefile luôn dùng tab thật vì make yêu cầu, các file khác theo preference.
pub fn indent_for(path: Option<&Path>, width: u8, with_tabs: bool) -> String {
    let name = path.and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase());
    let makefile = matches!(name.as_deref(), Some(n) if n == "makefile" || n == "gnumakefile" || n.ends_with(".mk"));
    if makefile || with_tabs {
        "\t".to_string()
    } else {
        " ".repeat(usize::from(width))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_languages_by_name() {
        assert_eq!(lang_for(Some(Path::new("ghi-chu.md"))), Lang::Markdown);
        assert_eq!(lang_for(Some(Path::new("main.rs"))), Lang::CLike);
        assert_eq!(lang_for(Some(Path::new("Makefile"))), Lang::Hash);
        assert_eq!(lang_for(None), Lang::Plain);
    }

    #[test]
    fn code_tokens() {
        let toks = tokenize(Lang::CLike, "fn run(x: u8) // hi");
        assert_eq!(toks[0], Tok::Keyword);
        assert_eq!(toks[3], Tok::Func);
        assert_eq!(toks[toks.len() - 1], Tok::Comment);
        let toks = tokenize(Lang::CLike, "let s = \"a\\\"b\"; 42");
        assert_eq!(toks[8], Tok::Str);
        assert_eq!(toks[toks.len() - 1], Tok::Number);
    }

    #[test]
    fn markdown_heading_and_code() {
        assert!(tokenize(Lang::Markdown, "## Tiêu đề").iter().all(|t| *t == Tok::Heading));
        let toks = tokenize(Lang::Markdown, "dùng `ls` ở đây");
        assert_eq!(toks[5], Tok::Code);
        assert_eq!(toks[0], Tok::Plain);
    }
}

#[cfg(test)]
mod language_table_tests {
    use super::*;

    fn lang(id: &str, extensions: &[&str], file_names: &[&str], line: &str, block: (&str, &str)) -> Language {
        Language {
            id: id.into(),
            extensions: extensions.iter().map(|s| s.to_string()).collect(),
            file_names: file_names.iter().map(|s| s.to_string()).collect(),
            line_comment: line.into(),
            block_open: block.0.into(),
            block_close: block.1.into(),
            family: String::new(),
        }
    }

    fn table() -> LanguageTable {
        LanguageTable::new(vec![
            lang("rust", &["rs"], &[], "//", ("", "")),
            lang("make", &["mk"], &["Makefile"], "#", ("", "")),
            lang("css", &["css"], &[], "", ("/*", "*/")),
            lang("html", &["html"], &[], "", ("<!--", "-->")),
            lang("json", &["json"], &[], "", ("", "")),
        ])
    }

    #[test]
    fn each_kind_of_comment_comes_from_its_entry() {
        let table = table();
        let at = |name: &str| comment_for(&table, Some(Path::new(name)));
        assert_eq!(at("/p/a.rs"), Comment::Line("//".into()));
        assert_eq!(at("/p/Makefile"), Comment::Line("#".into()));
        assert_eq!(at("/p/makefile"), Comment::Line("#".into()), "tên file không phân biệt hoa thường");
        assert_eq!(at("/p/a.css"), Comment::Block("/*".into(), "*/".into()));
        assert_eq!(at("/p/a.html"), Comment::Block("<!--".into(), "-->".into()));
        assert_eq!(at("/p/a.json"), Comment::None, "JSON không có bình luận");
        assert_eq!(at("/p/notes.txt"), Comment::None);
        assert_eq!(comment_for(&table, None), Comment::None);
    }

    #[test]
    fn a_file_name_beats_an_extension_and_an_empty_table_comments_nothing() {
        let table = LanguageTable::new(vec![
            lang("ext", &["mk"], &[], "//", ("", "")),
            lang("name", &[], &["Makefile"], "#", ("", "")),
        ]);
        assert_eq!(comment_for(&table, Some(Path::new("/p/Makefile"))), Comment::Line("#".into()));
        assert_eq!(comment_for(&table, Some(Path::new("/p/x.mk"))), Comment::Line("//".into()));
        assert_eq!(comment_for(&LanguageTable::default(), Some(Path::new("/p/a.rs"))), Comment::None);
    }

    #[test]
    fn markdown_and_images_have_a_preview_and_other_files_do_not() {
        use std::path::Path;
        assert_eq!(views_for(Some(Path::new("docs/README.MD"))), &[ViewKind::Text, ViewKind::Preview]);
        assert_eq!(views_for(Some(Path::new("logo.svg"))), &[ViewKind::Text, ViewKind::Preview]);
        assert_eq!(views_for(Some(Path::new("main.rs"))), &[ViewKind::Text]);
        assert_eq!(views_for(None), &[ViewKind::Text]);
    }
}
