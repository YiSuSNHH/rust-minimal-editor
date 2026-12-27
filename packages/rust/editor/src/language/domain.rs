//! Dữ liệu trao đổi với language server. Cột luôn tính theo ký tự, như `Document`.

use std::path::{Component, Path, PathBuf};

use crate::completion::domain::Completion;
use crate::document::domain::text::Pos;

/// Một họ ngôn ngữ dùng chung một server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Family {
    Rust,
    TypeScript,
    Php,
}

impl Family {
    pub const ALL: [Family; 3] = [Family::Rust, Family::TypeScript, Family::Php];

    /// Giá trị của dimension `language` trên mối cắm.
    pub fn code(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Php => "php",
        }
    }

    /// Đọc từ mã họ trong bảng ngôn ngữ, ví dụ `rust`. Mã lạ thì không có server.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|family| family.code() == code)
    }
}

/// Họ server của file theo bảng ngôn ngữ. File không thuộc ngôn ngữ nào có server thì `None`.
pub fn family_in(table: &crate::file_view::domain::LanguageTable, path: &Path) -> Option<Family> {
    table.identify(path).and_then(|language| Family::from_code(&language.family))
}

#[cfg(test)]
mod family_tests {
    use super::*;
    use crate::file_view::domain::{Language, LanguageTable};

    fn entry(id: &str, extensions: &[&str], family: &str) -> Language {
        Language {
            id: id.into(),
            extensions: extensions.iter().map(|s| s.to_string()).collect(),
            family: family.into(),
            ..Language::default()
        }
    }

    #[test]
    fn a_file_gets_its_server_from_its_language_entry() {
        let table = LanguageTable::new(vec![
            entry("typescript", &["ts", "tsx", "js"], "typescript"),
            entry("rust", &["rs"], "rust"),
            entry("css", &["css"], ""),
        ]);
        assert_eq!(family_in(&table, Path::new("/p/a.tsx")), Some(Family::TypeScript));
        assert_eq!(family_in(&table, Path::new("/p/a.rs")), Some(Family::Rust));
        assert_eq!(family_in(&table, Path::new("/p/a.css")), None, "không có họ thì không có server");
        assert_eq!(family_in(&table, Path::new("/p/a.txt")), None);
        assert_eq!(Family::from_code("cobol"), None);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub start: Pos,
    pub end: Pos,
    /// `false` là cảnh báo.
    pub error: bool,
    pub message: String,
    /// Nguyên văn server gửi, trả lại khi hỏi gợi ý. `editor` không đọc.
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub start: Pos,
    pub end: Pos,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdit {
    pub path: PathBuf,
    pub edits: Vec<TextEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub id: u64,
    pub title: String,
}

/// Một chỗ được khai báo: file và vị trí (dòng, cột đếm bằng ký tự).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub pos: Pos,
}

/// Việc nền của server (`$/progress`), ví dụ lập chỉ mục. `None` nghĩa là server không gửi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    Begin { token: String, title: String, percent: Option<u32> },
    Report { token: String, message: Option<String>, percent: Option<u32> },
    End { token: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Diagnostics { path: PathBuf, items: Vec<Diagnostic> },
    Progress(Progress),
    /// Khai báo của lần hỏi gần nhất. Rỗng là không có khai báo.
    Definition(Vec<Target>),
    /// Khai báo chỉ nằm trong thư viện đi kèm server (ví dụ `phar://`), app chưa mở được.
    Library,
    Actions(Vec<Action>),
    /// `incomplete`: server chưa gửi hết, gõ thêm thì phải hỏi lại.
    Completions { items: Vec<Completion>, incomplete: bool },
    /// Dòng import của mục vừa chọn.
    Import(Vec<TextEdit>),
    Edit(Vec<FileEdit>),
    /// Bản sửa bị từ chối, ví dụ tạo file hoặc ra ngoài thư mục.
    Refused,
    /// Server không chạy được hoặc đã thoát.
    Stopped(String),
}

/// File nằm hẳn trong `root`, không đi lên bằng `..`. Symlink do app giải trước.
pub fn inside(root: &Path, path: &Path) -> bool {
    path.starts_with(root) && !path.components().any(|part| part == Component::ParentDir)
}

/// Cột tính theo đơn vị UTF-16 sang cột tính theo ký tự.
pub fn char_col(line: &str, units: usize) -> usize {
    let mut seen = 0;
    line.chars()
        .take_while(|c| {
            seen += c.len_utf16();
            seen <= units
        })
        .count()
}

/// Cột ký tự sang đơn vị UTF-16.
pub fn utf16_col(line: &str, col: usize) -> usize {
    line.chars().take(col).map(char::len_utf16).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_columns_round_trip_with_vietnamese_and_emoji() {
        let line = "a😀ế = b";
        assert_eq!(utf16_col(line, 2), 3);
        assert_eq!(char_col(line, 3), 2);
        assert_eq!(char_col(line, 2), 1, "giữa cặp surrogate thì lùi về đầu ký tự");
        assert_eq!(char_col(line, 99), line.chars().count());
    }

    #[test]
    fn only_paths_under_the_folder_are_inside() {
        assert!(inside(Path::new("/w"), Path::new("/w/a.rs")));
        assert!(!inside(Path::new("/w"), Path::new("/w/../etc/passwd")));
        assert!(!inside(Path::new("/w"), Path::new("/ww/a.rs")));
    }
}
