//! Đọc và ghi `keybindings.toml`. Ghi bằng `toml_edit` để giữ ghi chú người dùng đã viết.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use toml_edit::{Item, Table, Value};

use super::domain::{KeyChord, Keymap};
use crate::notice::keymap_error;
use crate::settings::engine::{keybindings_path, parse, read, read_document, write};

/// Đọc file của người dùng vào `keymap`. Không có file là bình thường.
pub fn load(dir: &Path, keymap: &mut Keymap) -> Vec<String> {
    let mut errors = Vec::new();
    if let Some(text) = read(&keybindings_path(dir), &mut errors) {
        errors.extend(apply_keybindings(keymap, &text));
    }
    errors
}

/// Đọc `[keys]`. Mục sai bị bỏ qua và báo lỗi, các mục khác vẫn áp dụng.
pub fn apply_keybindings(keymap: &mut Keymap, text: &str) -> Vec<String> {
    let keys = match parse(text).and_then(|config| {
        config.get::<BTreeMap<String, String>>("keys").or_else(|error| match error {
            core_config::ConfigError::Missing(_) => Ok(BTreeMap::new()),
            other => Err(other.to_string()),
        }).map_err(|error| error.to_string())
    }) {
        Ok(keys) => keys,
        Err(error) => return vec![format!("keybindings.toml: {error}")],
    };
    keymap
        .apply(keys.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .iter()
        .map(|error| format!("keybindings.toml: {}", keymap_error(error)))
        .collect()
}

/// Ghi phím tắt khác mặc định vào `[keys]`. Mục vẫn đúng thì giữ nguyên, mục hết hiệu lực thì xóa,
/// mục người dùng viết mà không nhận ra thì không đụng tới.
pub fn write_keybindings(dir: &Path, overrides: &[(KeyChord, Option<String>)]) -> io::Result<()> {
    let path = keybindings_path(dir);
    let mut doc = read_document(&path)?;
    let wanted: std::collections::BTreeMap<String, String> = overrides
        .iter()
        .map(|(chord, command)| (chord.to_string(), command.clone().unwrap_or_default()))
        .collect();
    if !doc.contains_key("keys") {
        doc.insert("keys", Item::Table(Table::new()));
    }
    let keys = doc["keys"].as_table_mut().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, crate::i18n::tf("settings.not_table", &["keys"]))
    })?;

    let existing: Vec<(String, String, String)> = keys
        .iter()
        .map(|(raw, item)| {
            let value = item.as_value().and_then(Value::as_str).unwrap_or_default().to_string();
            let normalized = KeyChord::parse(raw).map(|chord| chord.to_string()).unwrap_or_default();
            (raw.to_string(), normalized, value)
        })
        .collect();
    let mut kept = std::collections::BTreeSet::new();
    for (raw, normalized, value) in existing {
        if normalized.is_empty() {
            continue;
        }
        match wanted.get(&normalized) {
            Some(name) => {
                kept.insert(normalized);
                if *name != value {
                    keys.insert(&raw, Item::Value(Value::from(name.as_str())));
                }
            }
            None => {
                keys.remove(&raw);
            }
        }
    }
    for (chord, name) in &wanted {
        if !kept.contains(chord) {
            keys.insert(chord, Item::Value(Value::from(name.as_str())));
        }
    }
    if keys.is_empty() {
        doc.remove("keys");
    }
    write(&path, &doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::default_keymap;
    use crate::settings::engine::scratch;

    fn chord(text: &str) -> KeyChord {
        KeyChord::parse(text).unwrap()
    }

    #[test]
    fn keybindings_file_overrides_defaults() {
        let mut keymap = default_keymap();
        let errors = apply_keybindings(&mut keymap, "[keys]\n\"ctrl+b\" = \"view.explorer\"\n\"ctrl+y\" = \"\"\n");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(keymap.lookup(&chord("ctrl+b")), Some("view.explorer"));
        assert_eq!(keymap.lookup(&chord("ctrl+y")), None);
    }

    #[test]
    fn keybinding_override_keeps_user_comments_and_other_keys() {
        let dir = scratch("keys");
        let original = "# phím của tôi\n[keys]\n\"ctrl+b\" = \"view.explorer\"\n\"ctrl+j\" = \"app.quit\"\n";
        std::fs::write(keybindings_path(&dir), original).unwrap();
        // Gán ctrl+k cho sidebar và tắt ctrl+b. ctrl+j không có trong danh sách nên bị xóa khỏi file.
        let overrides = vec![(chord("ctrl+k"), Some("view.explorer".to_string())), (chord("ctrl+b"), None)];
        write_keybindings(&dir, &overrides).unwrap();
        let text = std::fs::read_to_string(keybindings_path(&dir)).unwrap();
        assert!(text.contains("# phím của tôi"), "{text}");
        assert!(text.contains("\"ctrl+k\" = \"view.explorer\""), "{text}");
        assert!(text.contains("\"ctrl+b\" = \"\""), "{text}");
        assert!(!text.contains("ctrl+j"), "{text}");
        let mut keymap = default_keymap();
        let errors = apply_keybindings(&mut keymap, &text);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(keymap.lookup(&chord("ctrl+k")), Some("view.explorer"));
        assert_eq!(keymap.lookup(&chord("ctrl+b")), None);
    }

    #[test]
    fn empty_overrides_remove_the_keys_table_we_created() {
        let dir = scratch("keys-empty");
        write_keybindings(&dir, &[(chord("ctrl+k"), Some("view.explorer".to_string()))]).unwrap();
        write_keybindings(&dir, &[]).unwrap();
        let text = std::fs::read_to_string(keybindings_path(&dir)).unwrap();
        assert!(!text.contains("[keys]"), "{text}");
    }

    #[test]
    fn missing_directory_leaves_the_defaults_without_errors() {
        let mut keymap = default_keymap();
        assert!(load(Path::new("/nonexistent/yisus-test"), &mut keymap).is_empty());
        assert!(keymap.overrides().is_empty());
    }
}
