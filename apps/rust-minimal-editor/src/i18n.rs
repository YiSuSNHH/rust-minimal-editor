//! Chữ của app. Mỗi module có `lang/vn.toml` và `lang/en.toml`, còn ở đây gom chúng lại.
//! Cơ chế (ngôn ngữ đang chọn, nạp bảng, điền tham số) nằm ở platform `i18n`.
//!
//! - `t("module.khóa")` và `tf("module.khóa", &[..])`: chữ theo ngôn ngữ đang chọn.
//! - `text_id("module.khóa")`: id lưu trong registry, được dịch bằng `label` lúc vẽ.
//!
//! Test ở cuối file giữ hai ngôn ngữ đủ khóa, và mọi id viết trong mã đều có thật.

use std::sync::LazyLock;

use yisus_core_i18n::{Catalog, Source};
pub use yisus_core_i18n::{Language, current, fill, set};

/// Ngôn ngữ của máy, dùng khi người dùng chưa chọn. Đọc theo thứ tự ưu tiên của POSIX.
/// Test luôn dùng tiếng Việt để không phụ thuộc máy chạy.
pub fn system() -> Language {
    if cfg!(test) {
        return Language::Vn;
    }
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
    Language::from_locale(&locale.unwrap_or_default())
}

macro_rules! sources {
    ($($namespace:literal => $folder:literal,)*) => {
        &[$(Source {
            namespace: $namespace,
            vn: include_str!(concat!($folder, "lang/vn.toml")),
            en: include_str!(concat!($folder, "lang/en.toml")),
        },)*]
    };
}

/// Module mới có chữ thì thêm một dòng ở đây.
const SOURCES: &[Source] = sources![
    "app" => "",
    "breadcrumb" => "breadcrumb/",
    "code_action" => "code_action/",
    "language" => "language/",
    "document" => "document/",
    "explorer" => "explorer/",
    "find" => "find/",
    "folder_search" => "folder_search/",
    "keymap" => "keymap/",
    "notice" => "notice/",
    "quick_open" => "quick_open/",
    "open_folder" => "open_folder/",
    "recent_folders" => "recent_folders/",
    "replace" => "replace/",
    "start_page" => "start_page/",
    "save_as" => "save_as/",
    "settings" => "settings/",
    "terminal" => "terminal/",
    "theme" => "theme/",
    "unsaved_dialog" => "unsaved_dialog/",
    "watch" => "watch/",
    "window" => "window/",
];

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| Catalog::load(SOURCES).expect("bảng chữ đi kèm app"));

/// Chữ của `id`, hoặc `None` nếu không có.
pub fn translate(id: &str) -> Option<&'static str> {
    CATALOG.get(current(), id)
}

/// Chữ của `id` theo ngôn ngữ đang chọn. Id sai thì hiện chính id, test giữ để không xảy ra.
pub fn t(id: &'static str) -> &'static str {
    translate(id).unwrap_or(id)
}

pub fn tf(id: &'static str, args: &[&str]) -> String {
    fill(t(id), args)
}

/// Đánh dấu một id sẽ được dịch sau, để test thấy nó.
pub const fn text_id(id: &'static str) -> &'static str {
    id
}

/// Tên lấy từ registry: id thì dịch, chữ thường (ví dụ số `4`) thì giữ nguyên.
pub fn label(title: &str) -> String {
    translate(title).unwrap_or(title).to_string()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use super::*;

    /// Id ghép lúc chạy, được kiểm bằng cách duyệt danh sách nguồn của chúng.
    const BUILT: [&str; 2] = ["keymap.command.", "theme.color."];

    fn sources_in(dir: &Path, out: &mut String) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources_in(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("src/i18n.rs") {
                out.push_str(&fs::read_to_string(path).unwrap());
            }
        }
    }

    /// Mọi chuỗi đứng ngay sau `t(`, `tf(` hoặc `text_id(` trong mã nguồn.
    fn ids_in_code() -> BTreeSet<String> {
        let mut code = String::new();
        sources_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
        let mut found = BTreeSet::new();
        for call in ["t(", "tf(", "text_id("] {
            for (at, _) in code.match_indices(call) {
                let inside_a_name = code[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
                let Some(quoted) = code[at + call.len()..].trim_start().strip_prefix('"') else { continue };
                let id: String = quoted.chars().take_while(|c| *c != '"').collect();
                if !inside_a_name && id.contains('.') && !id.contains(' ') {
                    found.insert(id);
                }
            }
        }
        found
    }

    #[test]
    fn every_language_has_every_text() {
        assert_eq!(CATALOG.mismatches(), Vec::<String>::new());
    }

    #[test]
    fn ids_written_in_code_exist_and_no_text_is_left_unused() {
        let used = ids_in_code();
        let known = CATALOG.ids();
        let unknown: Vec<&String> = used.iter().filter(|id| !known.contains(id.as_str())).collect();
        assert!(unknown.is_empty(), "id không có trong bảng chữ: {unknown:?}");
        let unused: Vec<&&str> =
            known.iter().filter(|id| !used.contains(**id) && !BUILT.iter().any(|prefix| id.starts_with(prefix))).collect();
        assert!(unused.is_empty(), "chữ không còn ai dùng: {unused:?}");
    }

    #[test]
    fn every_command_and_color_has_a_name() {
        for command in crate::keymap::COMMANDS {
            assert!(translate(&format!("keymap.command.{}", command.name)).is_some(), "{}", command.name);
        }
        for (color, _) in crate::theme::COLORS {
            assert!(translate(&format!("theme.color.{color}")).is_some(), "{color}");
        }
    }
}
