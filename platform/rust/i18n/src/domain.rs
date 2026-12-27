//! Ngôn ngữ, bảng chữ và quy tắc của chúng.
//!
//! Mỗi module có một `Source`: một không gian tên và một bảng TOML cho mỗi ngôn ngữ.
//! Id đầy đủ là `<không gian tên>.<khóa>`. Bảng lồng nhau được nối bằng dấu chấm.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Vn,
    En,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::Vn, Self::En];

    /// Mã ghi trong file cài đặt.
    pub fn code(self) -> &'static str {
        match self {
            Self::Vn => "vn",
            Self::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.code() == code)
    }

    /// Ngôn ngữ hợp với locale của máy, ví dụ `vi_VN.UTF-8`. Không phải tiếng Việt thì dùng tiếng Anh.
    pub fn from_locale(locale: &str) -> Self {
        let name = locale.split(['_', '-', '.', '@']).next().unwrap_or_default();
        if name.eq_ignore_ascii_case("vi") { Self::Vn } else { Self::En }
    }
}

/// Bảng chữ của một module.
pub struct Source {
    pub namespace: &'static str,
    pub vn: &'static str,
    pub en: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CatalogError {
    /// TOML sai cú pháp, kể cả khóa bị lặp.
    Parse { namespace: &'static str, language: Language, message: String },
    /// Giá trị không phải chuỗi hay bảng.
    NotText { id: String },
    /// Hai `Source` cho cùng một id.
    Duplicate { id: String },
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { namespace, language, message } => write!(f, "{namespace}/{}: {message}", language.code()),
            Self::NotText { id } => write!(f, "{id}: not a string"),
            Self::Duplicate { id } => write!(f, "{id}: defined twice"),
        }
    }
}

impl std::error::Error for CatalogError {}

/// Mọi chữ của một app, theo ngôn ngữ rồi theo id.
pub struct Catalog {
    tables: [BTreeMap<String, String>; 2],
}

impl Catalog {
    pub fn load(sources: &[Source]) -> Result<Self, CatalogError> {
        let mut tables = [BTreeMap::new(), BTreeMap::new()];
        for source in sources {
            for (language, text) in [(Language::Vn, source.vn), (Language::En, source.en)] {
                let table: toml::Table = text.parse().map_err(|error: toml::de::Error| CatalogError::Parse {
                    namespace: source.namespace,
                    language,
                    message: error.to_string(),
                })?;
                flatten(source.namespace, table, &mut tables[language as usize])?;
            }
        }
        Ok(Self { tables })
    }

    pub fn get(&self, language: Language, id: &str) -> Option<&str> {
        self.tables[language as usize].get(id).map(String::as_str)
    }

    /// Mọi id có ở ít nhất một ngôn ngữ.
    pub fn ids(&self) -> BTreeSet<&str> {
        self.tables.iter().flat_map(|table| table.keys().map(String::as_str)).collect()
    }

    /// Chỗ các ngôn ngữ lệch nhau: thiếu id, hoặc khác bộ `{n}`. Rỗng là đủ. Dùng trong test của app.
    pub fn mismatches(&self) -> Vec<String> {
        let mut found = Vec::new();
        for id in self.ids() {
            let texts = Language::ALL.map(|language| self.get(language, id));
            match texts {
                [Some(vn), Some(en)] if placeholders(vn) != placeholders(en) => {
                    found.push(format!("{id}: different placeholders"));
                }
                [Some(_), Some(_)] => {}
                [vn, _] => found.push(format!("{id}: missing in {}", if vn.is_none() { "vn" } else { "en" })),
            }
        }
        found
    }
}

fn flatten(prefix: &str, table: toml::Table, out: &mut BTreeMap<String, String>) -> Result<(), CatalogError> {
    for (key, value) in table {
        let id = format!("{prefix}.{key}");
        match value {
            toml::Value::String(text) => {
                if out.insert(id.clone(), text).is_some() {
                    return Err(CatalogError::Duplicate { id });
                }
            }
            toml::Value::Table(inner) => flatten(&id, inner, out)?,
            _ => return Err(CatalogError::NotText { id }),
        }
    }
    Ok(())
}

/// Đoạn `{số}` ở đầu `text`: số và độ dài tính bằng byte.
fn slot(text: &str) -> Option<(usize, usize)> {
    let rest = text.strip_prefix('{')?;
    let end = rest.find('}')?;
    let digits = &rest[..end];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((digits.parse().ok()?, end + 2))
}

fn placeholders(text: &str) -> BTreeSet<usize> {
    text.match_indices('{').filter_map(|(at, _)| slot(&text[at..]).map(|(index, _)| index)).collect()
}

/// Điền `{0}`, `{1}`... trong một lượt, nên đối số có chứa `{1}` không bị thay tiếp.
/// Chỗ không có đối số được giữ nguyên.
pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match slot(rest).and_then(|(index, length)| args.get(index).map(|arg| (arg, length))) {
            Some((arg, length)) => {
                out.push_str(arg);
                rest = &rest[length..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(vn: &'static str, en: &'static str) -> Result<Catalog, CatalogError> {
        Catalog::load(&[Source { namespace: "a", vn, en }])
    }

    #[test]
    fn nested_tables_become_dotted_ids() {
        let catalog = load("x = \"một\"\ny.z = \"hai\"", "x = \"one\"\ny.z = \"two\"").unwrap();
        assert_eq!(catalog.get(Language::Vn, "a.y.z"), Some("hai"));
        assert_eq!(catalog.get(Language::En, "a.x"), Some("one"));
        assert_eq!(catalog.get(Language::En, "a.none"), None);
        assert!(catalog.mismatches().is_empty());
    }

    #[test]
    fn missing_ids_and_placeholders_are_reported() {
        let catalog = load("x = \"{0}\"\ny = \"v\"", "x = \"none\"\nz = \"e\"").unwrap();
        assert_eq!(catalog.mismatches(), ["a.x: different placeholders", "a.y: missing in en", "a.z: missing in vn"]);
    }

    #[test]
    fn bad_tables_are_refused() {
        assert!(matches!(load("x = \"1\"\nx = \"2\"", ""), Err(CatalogError::Parse { .. })));
        assert_eq!(load("x = 1", "").err(), Some(CatalogError::NotText { id: "a.x".into() }));
    }

    #[test]
    fn fill_replaces_numbered_slots_once() {
        assert_eq!(fill("{1} trước {0}", &["a", "b"]), "b trước a");
        assert_eq!(fill("{0} {1}", &["{1}", "x"]), "{1} x");
        assert_eq!(fill("{ \"k\": {2} }", &[]), "{ \"k\": {2} }");
    }

    #[test]
    fn only_a_vietnamese_locale_gives_vietnamese() {
        for locale in ["vi", "vi_VN", "vi_VN.UTF-8", "vi-VN", "VI_vn.utf8"] {
            assert_eq!(Language::from_locale(locale), Language::Vn, "{locale}");
        }
        for locale in ["", "C", "C.UTF-8", "POSIX", "en_US.UTF-8", "fr_FR", "vie", "de_VI"] {
            assert_eq!(Language::from_locale(locale), Language::En, "{locale}");
        }
    }

    #[test]
    fn codes_round_trip() {
        assert_eq!(Language::from_code("en"), Some(Language::En));
        assert_eq!(Language::from_code("fr"), None);
    }
}
