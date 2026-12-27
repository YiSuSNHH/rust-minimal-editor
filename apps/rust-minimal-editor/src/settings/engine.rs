//! Thư mục cấu hình, đọc và ghi `settings.toml`, ghi `layout.json`. App không tự tạo file; file
//! được tạo khi người dùng đổi một cài đặt. Ghi bằng `toml_edit` để giữ ghi chú và thứ tự.

use crate::i18n::{t, tf};
use std::io;
use std::path::{Path, PathBuf};

use core_config::Config;
use core_helper::Env;
use editor::{DocumentStore, StoreError};
use toml_edit::{DocumentMut, Item, Table, Value};

use super::service::Settings;
use crate::brand;
use crate::document::engine::FileStore;

/// `$XDG_CONFIG_HOME/rust-minimal-editor`, mặc định `~/.config/rust-minimal-editor`.
pub fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join(brand::ID))
}

/// `$XDG_STATE_HOME/rust-minimal-editor`, mặc định `~/.local/state/rust-minimal-editor`. Dữ liệu app tự nhớ, không phải cấu hình.
pub fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))?;
    Some(base.join(brand::ID))
}

/// Đổi tên thư mục cấu hình và thư mục trạng thái của tên app cũ. Trả các lỗi cần báo.
pub fn move_old_dirs() -> Vec<String> {
    [config_dir(), state_dir()]
        .into_iter()
        .flatten()
        .filter_map(|dir| {
            let old = dir.with_file_name(brand::OLD_ID);
            move_dir(&old, &dir).err().map(|error| format!("{}: {error}", old.display()))
        })
        .collect()
}

/// Chỉ chuyển khi có thư mục cũ và chưa có gì ở chỗ mới, nên không bao giờ ghi đè.
fn move_dir(old: &Path, new: &Path) -> io::Result<()> {
    if new.symlink_metadata().is_ok() || !old.is_dir() {
        return Ok(());
    }
    std::fs::rename(old, new)
}

pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.toml")
}

pub fn keybindings_path(dir: &Path) -> PathBuf {
    dir.join("keybindings.toml")
}

pub fn layout_path(dir: &Path) -> PathBuf {
    dir.join("layout.json")
}

/// Đọc `settings.toml` vào `settings`. Trả bên của sidebar theo bản trước (nếu có ghi) và mọi lỗi.
pub fn load(dir: &Path, settings: &mut Settings) -> (Option<String>, Vec<String>) {
    let mut errors = Vec::new();
    let Some(text) = read(&settings_path(dir), &mut errors) else {
        return (None, errors);
    };
    errors.extend(apply_settings(settings, &text));
    (sidebar_side(&text), errors)
}

/// Ngôn ngữ đã ghi trong `settings.toml`. Đọc trước khi dựng module để chữ đúng ngay từ đầu.
pub fn language(dir: &Path) -> Option<crate::i18n::Language> {
    let text = std::fs::read_to_string(settings_path(dir)).ok()?;
    let table = parse(&text).ok()?.get::<toml::Table>("appearance").ok()?;
    crate::i18n::Language::from_code(table.get("language")?.as_str()?)
}

fn sidebar_side(text: &str) -> Option<String> {
    let table = parse(text).ok()?.get::<toml::Table>("appearance").ok()?;
    table.get("sidebar")?.as_str().map(str::to_string)
}

/// Đọc một file. Không có file là bình thường. Lỗi khác thì ghi vào `errors`.
pub fn read(path: &Path, errors: &mut Vec<String>) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            errors.push(format!("{}: {error}", path.display()));
            None
        }
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    // Không đưa biến môi trường vào: file cấu hình không cần nội suy.
    Config::from_toml(text, &Env::from_pairs([])).map_err(|error| error.to_string())
}

/// Đọc các mục `[appearance]` và `[preferences]`. Mục sai bị bỏ qua và báo lỗi.
/// `appearance.sidebar` của bản trước không còn là cài đặt: trả riêng, không báo là khóa lạ.
pub fn apply_settings(settings: &mut Settings, text: &str) -> Vec<String> {
    let config = match parse(text) {
        Ok(config) => config,
        Err(error) => return vec![format!("settings.toml: {error}")],
    };
    let mut errors = Vec::new();
    for group in ["appearance", "preferences"] {
        let Ok(table) = config.get::<toml::Table>(group) else {
            continue;
        };
        for (name, value) in table {
            let text = match value {
                toml::Value::String(s) => s,
                toml::Value::Integer(i) => i.to_string(),
                toml::Value::Boolean(b) => b.to_string(),
                _ => {
                    errors.push(format!("settings.toml: {}", tf("settings.bad_value", &[&format!("{group}.{name}")])));
                    continue;
                }
            };
            if group == "appearance" && name == "sidebar" {
                continue;
            }
            if let Err(error) = settings.set(&format!("{group}.{name}"), &text) {
                errors.push(format!("settings.toml: {error}"));
            }
        }
    }
    errors
}

pub fn read_document(path: &Path) -> io::Result<DocumentMut> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    text.parse::<DocumentMut>()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, tf("settings.edit_by_hand", &[&error.to_string()])))
}

pub fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    FileStore.write(path, text.as_bytes()).map(|_| ()).map_err(|error| match error {
        StoreError::Io(error) => error,
        StoreError::HardLinked { links } => {
            io::Error::other(tf("settings.hard_linked", &[&links.to_string()]))
        }
    })
}

/// Ghi mọi cài đặt đã biết: mục bằng mặc định thì bị xóa khỏi file, mục khác thì đặt đúng kiểu.
/// Khóa app không biết thì không đụng tới.
pub fn write_settings(dir: &Path, settings: &Settings) -> io::Result<()> {
    let path = settings_path(dir);
    let mut doc = read_document(&path)?;
    let mut groups = Vec::new();
    for field in settings.fields() {
        let group = field.group.as_str();
        let table = doc.entry(group).or_insert(Item::Table(Table::new())).as_table_mut().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, tf("settings.not_table", &[group]))
        })?;
        match settings.changed(&field.full) {
            Some(yisus_core_entity::Value::Text(text)) => {
                table.insert(&field.key, Item::Value(Value::from(text.as_str())));
            }
            Some(yisus_core_entity::Value::Number(number)) => {
                table.insert(&field.key, Item::Value(Value::from(*number)));
            }
            Some(yisus_core_entity::Value::Flag(flag)) => {
                table.insert(&field.key, Item::Value(Value::from(*flag)));
            }
            None => {
                table.remove(&field.key);
            }
        }
        if !groups.contains(&field.group) {
            groups.push(field.group.clone());
        }
    }
    // Bảng rỗng không để lại trong file.
    for group in groups {
        if doc.get(&group).and_then(Item::as_table).is_some_and(Table::is_empty) {
            doc.remove(&group);
        }
    }
    write(&path, &doc.to_string())
}

/// Ghi chỗ cắm của một module vào `layout.json`, giữ các mục khác. File có ghi chú thì không
/// ghi, vì ghi lại sẽ làm mất ghi chú.
pub fn write_layout(dir: &Path, module: &str, plug: &str) -> io::Result<()> {
    let path = layout_path(dir);
    let invalid = |text: String| io::Error::new(io::ErrorKind::InvalidData, text);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => "{}".into(),
        Err(error) => return Err(error),
    };
    if crate::window::layout::strip_comments(&text) != text {
        return Err(invalid(t("settings.layout_comments").into()));
    }
    let mut json: serde_json::Value = serde_json::from_str(&text).map_err(|error| invalid(format!("layout.json: {error}")))?;
    let entry = json
        .as_object_mut()
        .map(|object| object.entry(module).or_insert_with(|| serde_json::json!({})))
        .and_then(serde_json::Value::as_object_mut)
        .ok_or_else(|| invalid(t("settings.layout_shape").into()))?;
    entry.insert("plug".into(), plug.into());
    let out = serde_json::to_string_pretty(&json).map_err(|error| invalid(error.to_string()))?;
    write(&path, &(out + "\n"))
}

/// Thư mục tạm riêng cho từng test, nằm trong `target/` của workspace.
#[cfg(test)]
pub fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/config-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_folder_moves_once_and_never_replaces_a_new_one() {
        let dir = scratch("move-old");
        let (old, new) = (dir.join("old"), dir.join("new"));
        move_dir(&old, &new).unwrap();
        assert!(!new.exists(), "không có thư mục cũ thì không làm gì");
        std::fs::create_dir_all(old.join("extensions")).unwrap();
        std::fs::write(old.join("settings.toml"), "cũ").unwrap();
        move_dir(&old, &new).unwrap();
        assert!(!old.exists() && new.join("extensions").is_dir());
        assert_eq!(std::fs::read_to_string(new.join("settings.toml")).unwrap(), "cũ");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.toml"), "khác").unwrap();
        move_dir(&old, &new).unwrap();
        assert_eq!(std::fs::read_to_string(new.join("settings.toml")).unwrap(), "cũ");
        assert!(old.exists());
    }

    fn fresh() -> Settings {
        Settings::new(crate::window::catalog::extensions())
    }

    fn text_of(settings: &Settings, key: &str) -> String {
        settings.text(key)
    }

    #[test]
    fn settings_read_typed_values_and_report_bad_ones() {
        let mut settings = fresh();
        let errors = apply_settings(
            &mut settings,
            "[appearance]\nsidebar = \"right\"\nfont_size = 20\nfont_family = \"Fira Code\"\n\n[preferences]\nindent_width = 3\nline_numbers = false\n",
        );
        assert_eq!(sidebar_side("[appearance]\nsidebar = \"right\"\n").as_deref(), Some("right"));
        assert_eq!(text_of(&settings, "appearance.font_size"), "20");
        assert_eq!(text_of(&settings, "appearance.font_family"), "Fira Code");
        assert_eq!(text_of(&settings, "preferences.line_numbers"), "false");
        assert_eq!(text_of(&settings, "preferences.indent_width"), "4", "3 không hợp lệ nên giữ mặc định");
        assert_eq!(errors.len(), 1, "{errors:?}");
    }

    #[test]
    fn broken_settings_file_keeps_defaults() {
        let mut settings = fresh();
        let errors = apply_settings(&mut settings, "[appearance\n");
        assert_eq!(errors.len(), 1);
        assert!(settings.overrides().is_empty());
    }

    #[test]
    fn terminal_preference_is_read_from_the_settings_file() {
        let mut settings = fresh();
        let errors = apply_settings(&mut settings, "[preferences]\nterminal = \"/tmp/term.sh\"\n");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(text_of(&settings, "preferences.terminal"), "/tmp/term.sh");
    }
    #[test]
    fn written_settings_read_back_the_same() {
        let dir = scratch("roundtrip");
        let mut settings = fresh();
        settings.set("appearance.font_size", "18").unwrap();
        settings.set("preferences.indent_width", "2").unwrap();
        write_settings(&dir, &settings).unwrap();
        let text = std::fs::read_to_string(settings_path(&dir)).unwrap();
        let mut back = fresh();
        assert!(apply_settings(&mut back, &text).is_empty(), "{text}");
        assert_eq!(back.overrides(), settings.overrides());
    }

    #[test]
    fn settings_keep_comments_and_drop_values_back_to_default() {
        let dir = scratch("comments");
        let original = "# ghi chú của tôi\n[appearance]\n# cỡ chữ\nfont_size = 15\nfont_size_note = 1\n";
        std::fs::write(settings_path(&dir), original).unwrap();
        let mut settings = fresh();
        settings.set("appearance.font_size", "18").unwrap();
        write_settings(&dir, &settings).unwrap();
        let text = std::fs::read_to_string(settings_path(&dir)).unwrap();
        assert!(text.contains("# ghi chú của tôi"), "{text}");
        assert!(text.contains("font_size = 18"), "{text}");
        assert!(text.contains("font_size_note = 1"), "khóa lạ phải còn: {text}");

        settings.set("appearance.font_size", "15").unwrap();
        write_settings(&dir, &settings).unwrap();
        let text = std::fs::read_to_string(settings_path(&dir)).unwrap();
        assert!(!text.contains("font_size = "), "về mặc định thì bỏ khỏi file: {text}");
        assert!(text.contains("# ghi chú của tôi"), "{text}");
    }

    #[test]
    fn broken_file_is_never_overwritten() {
        let dir = scratch("broken");
        let broken = "[appearance\nfont_size = 18\n";
        std::fs::write(settings_path(&dir), broken).unwrap();
        let mut settings = fresh();
        settings.set("appearance.font_size", "20").unwrap();
        let error = write_settings(&dir, &settings).unwrap_err();
        assert!(error.to_string().contains("sửa file tay"), "{error}");
        assert_eq!(std::fs::read_to_string(settings_path(&dir)).unwrap(), broken);
    }

    #[test]
    fn layout_is_written_but_a_file_with_comments_is_left_alone() {
        let dir = scratch("layout-write");
        write_layout(&dir, "sidebar", "window.right").unwrap();
        write_layout(&dir, "switcher", "sidebar.bottom").unwrap();
        let text = std::fs::read_to_string(layout_path(&dir)).unwrap();
        assert!(text.contains("window.right") && text.contains("sidebar.bottom"), "{text}");

        let commented = "{ // của tôi\n}\n";
        std::fs::write(layout_path(&dir), commented).unwrap();
        assert!(write_layout(&dir, "sidebar", "window.left").unwrap_err().to_string().contains("ghi chú"));
        assert_eq!(std::fs::read_to_string(layout_path(&dir)).unwrap(), commented);
    }
}
