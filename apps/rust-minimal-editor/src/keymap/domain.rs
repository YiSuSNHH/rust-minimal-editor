//! Tổ hợp phím và bảng ánh xạ sang tên lệnh: mặc định cộng phần người dùng ghi đè.
//!
//! Dán (Ctrl+V) không nằm ở đây vì do hệ thống cửa sổ cung cấp nội dung clipboard.

use std::collections::{BTreeMap, HashMap};

/// Lý do một mục phím tắt bị bỏ qua. Giữ nguyên chữ người dùng đã viết.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapError {
    UnknownModifier { keys: String },
    UnsupportedKey { keys: String },
    /// Phím thường phải kèm Ctrl hoặc Alt.
    NeedsModifier { keys: String },
    UnknownCommand { keys: String, name: String },
}

/// Một tổ hợp phím đã chuẩn hóa, ví dụ `ctrl+shift+s`, `alt+1`, `f2`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Tên phím chữ thường: một ký tự, `f1`-`f12`, hoặc `tab`.
    pub key: String,
}

impl KeyChord {
    /// Đọc dạng `ctrl+alt+shift+phím`, không phân biệt hoa thường.
    /// Phím phải kèm Ctrl hoặc Alt, trừ phím chức năng, để không nuốt mất chữ đang gõ.
    pub fn parse(text: &str) -> Result<Self, KeymapError> {
        let lower = text.trim().to_lowercase();
        let mut parts: Vec<&str> = lower.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default().to_string();
        let mut chord = Self { ctrl: false, alt: false, shift: false, key };
        for part in parts {
            match part {
                "ctrl" => chord.ctrl = true,
                "alt" => chord.alt = true,
                "shift" => chord.shift = true,
                _ => return Err(KeymapError::UnknownModifier { keys: text.into() }),
            }
        }
        let function_key = chord
            .key
            .strip_prefix('f')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=12).contains(&n));
        let named = matches!(chord.key.as_str(), "tab" | "enter" | "space" | "arrowleft" | "arrowright" | "arrowup" | "arrowdown");
        if !function_key && !named && chord.key.chars().count() != 1 {
            return Err(KeymapError::UnsupportedKey { keys: text.into() });
        }
        if !function_key && !chord.ctrl && !chord.alt {
            return Err(KeymapError::NeedsModifier { keys: text.into() });
        }
        Ok(chord)
    }
}

/// Một lệnh mà bảng phím biết: tên, phím mặc định cách nhau bằng dấu cách, và tên cũ vẫn nhận.
pub struct Declared {
    pub name: String,
    pub keys: String,
    pub aliases: String,
}

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    bindings: HashMap<KeyChord, String>,
    defaults: HashMap<KeyChord, String>,
    /// Tên được viết trong file → tên lệnh.
    names: BTreeMap<String, String>,
}

impl Keymap {
    pub fn new(commands: &[Declared]) -> Self {
        let mut map = Self::default();
        for command in commands {
            for written in std::iter::once(command.name.as_str()).chain(command.aliases.split_whitespace()) {
                map.names.insert(written.into(), command.name.clone());
            }
            for chord in command.keys.split_whitespace().filter_map(|keys| KeyChord::parse(keys).ok()) {
                map.defaults.insert(chord, command.name.clone());
            }
        }
        map.bindings = map.defaults.clone();
        map
    }

    /// Ghi đè lên bảng mặc định. Tên lệnh rỗng là tắt tổ hợp đó.
    /// Mục sai bị bỏ qua và được trả lại kèm lý do, các mục khác vẫn áp dụng.
    pub fn apply<'a>(&mut self, entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<KeymapError> {
        let mut errors = Vec::new();
        for (keys, name) in entries {
            let chord = match KeyChord::parse(keys) {
                Ok(chord) => chord,
                Err(error) => {
                    errors.push(error);
                    continue;
                }
            };
            if name.is_empty() {
                self.bindings.remove(&chord);
            } else if let Some(command) = self.names.get(name) {
                self.bindings.insert(chord, command.clone());
            } else {
                errors.push(KeymapError::UnknownCommand { keys: keys.into(), name: name.into() });
            }
        }
        errors
    }

    pub fn lookup(&self, chord: &KeyChord) -> Option<&str> {
        self.bindings.get(chord).map(String::as_str)
    }

    /// Các tổ hợp của một lệnh, sắp theo chữ để trang cài đặt hiển thị ổn định.
    pub fn chords_of(&self, command: &str) -> Vec<KeyChord> {
        let mut chords: Vec<KeyChord> =
            self.bindings.iter().filter(|(_, c)| *c == command).map(|(chord, _)| chord.clone()).collect();
        chords.sort_by_key(ToString::to_string);
        chords
    }

    /// Gán `chord` cho `command`. Nếu tổ hợp đang thuộc lệnh khác thì lệnh đó bị bỏ tổ hợp này
    /// và được trả về để giao diện báo. Không đổi gì nếu tổ hợp trùng chính lệnh này.
    pub fn rebind(&mut self, command: &str, chord: KeyChord) -> Option<String> {
        let previous = self.bindings.insert(chord, command.into());
        previous.filter(|other| other != command)
    }

    /// Bỏ mọi tổ hợp của `command`, rồi trả về phím mặc định của lệnh đó.
    pub fn reset(&mut self, command: &str) {
        self.bindings.retain(|_, c| c != command);
        for (chord, default) in &self.defaults {
            if default == command {
                self.bindings.insert(chord.clone(), default.clone());
            }
        }
    }

    /// Phần khác với mặc định, dùng để ghi file. Tổ hợp bị tắt có lệnh `None`.
    pub fn overrides(&self) -> Vec<(KeyChord, Option<String>)> {
        let mut out = Vec::new();
        for (chord, command) in &self.bindings {
            if self.defaults.get(chord) != Some(command) {
                out.push((chord.clone(), Some(command.clone())));
            }
        }
        for chord in self.defaults.keys() {
            if !self.bindings.contains_key(chord) {
                out.push((chord.clone(), None));
            }
        }
        out.sort_by_key(|(chord, _)| chord.to_string());
        out
    }
}

impl std::fmt::Display for KeyChord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        parts.push(&self.key);
        f.write_str(&parts.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_default() -> Keymap {
        crate::keymap::default_keymap()
    }

    fn chord(text: &str) -> KeyChord {
        KeyChord::parse(text).unwrap()
    }

    #[test]
    fn defaults_cover_sidebar_and_save() {
        let map = map_default();
        assert_eq!(map.lookup(&chord("alt+1")), Some("view.explorer"));
        assert_eq!(map.lookup(&chord("Ctrl+S")), Some("file.save"));
        assert_eq!(map.lookup(&chord("ctrl+shift+s")), None);
    }

    #[test]
    fn overrides_disable_and_report_errors() {
        let mut map = map_default();
        let errors = map.apply([
            ("ctrl+b", "sidebar.toggle"),
            ("ctrl+y", ""),
            ("ctrl+k", "no.such"),
            ("x", "file.save"),
            ("meta+s", "file.save"),
        ]);
        assert_eq!(
            errors,
            [
                KeymapError::UnknownCommand { keys: "ctrl+k".into(), name: "no.such".into() },
                KeymapError::NeedsModifier { keys: "x".into() },
                KeymapError::UnknownModifier { keys: "meta+s".into() },
            ]
        );
        assert_eq!(map.lookup(&chord("ctrl+b")), Some("view.explorer"));
        assert_eq!(map.lookup(&chord("ctrl+y")), None);
        assert_eq!(map.lookup(&chord("ctrl+s")), Some("file.save"));
    }

    #[test]
    fn rebind_reports_the_command_it_takes_the_chord_from() {
        let mut map = map_default();
        assert_eq!(map.rebind("file.save", chord("ctrl+b")), None);
        assert_eq!(map.rebind("edit.undo", chord("ctrl+b")), Some("file.save".to_string()));
        assert_eq!(map.lookup(&chord("ctrl+b")), Some("edit.undo"));
        assert_eq!(map.rebind("edit.undo", chord("ctrl+b")), None, "gán lại chính nó không báo trùng");
    }

    #[test]
    fn reset_and_overrides_track_changes_from_defaults() {
        let mut map = map_default();
        assert!(map.overrides().is_empty());
        map.rebind("file.save", chord("ctrl+b"));
        map.reset("file.save");
        assert!(map.overrides().is_empty(), "{:?}", map.overrides());
        map.apply([("ctrl+y", "")]);
        map.rebind("edit.redo", chord("ctrl+r"));
        assert_eq!(
            map.overrides(),
            [(chord("ctrl+r"), Some("edit.redo".to_string())), (chord("ctrl+y"), None)]
        );
        assert_eq!(map.chords_of("edit.redo"), [chord("ctrl+r")]);
    }

    #[test]
    fn new_defaults_are_bound() {
        let map = map_default();
        assert_eq!(map.lookup(&chord("ctrl+shift+f")), Some("view.search"));
        assert_eq!(map.lookup(&chord("ctrl+,")), Some("settings.open"));
        assert_eq!(map.lookup(&chord("ctrl+`")), Some("terminal.open"));
        assert_eq!(map.lookup(&chord("ctrl+tab")), Some("tab.next"));
        assert_eq!(map.lookup(&chord("ctrl+shift+tab")), Some("tab.prev"));
        assert_eq!(map.lookup(&chord("ctrl+w")), Some("tab.close"));
        assert_eq!(map.lookup(&chord("ctrl+p")), Some("file.quickOpen"));
        assert_eq!(map.lookup(&chord("alt+r")), Some("folder.recent"));
        assert_eq!(map.lookup(&chord("ctrl+r")), Some("edit.replace"));
        assert_eq!(map.lookup(&chord("ctrl+alt+r")), Some("edit.replaceAll"));
    }

    #[test]
    fn function_keys_need_no_modifier() {
        assert_eq!(chord("F2").key, "f2");
        assert!(KeyChord::parse("f13").is_err());
    }

    #[test]
    fn arrow_keys_take_a_modifier_and_plain_arrows_are_refused() {
        assert_eq!(chord("alt+ArrowLeft").key, "arrowleft");
        assert!(KeyChord::parse("alt+arrowright").is_ok());
        assert!(matches!(KeyChord::parse("arrowleft"), Err(KeymapError::NeedsModifier { .. })));
    }

    #[test]
    fn tab_key_needs_a_modifier_like_other_plain_keys() {
        assert!(KeyChord::parse("ctrl+tab").is_ok());
        assert!(matches!(KeyChord::parse("tab"), Err(KeymapError::NeedsModifier { .. })));
    }
}
