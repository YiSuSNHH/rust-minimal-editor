//! Danh sách lệnh của app, bảng phím đang dùng và việc gán phím mới.

use crate::i18n::{t, tf, translate};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use yisus_core_entity::{Registry, Value};

use super::domain::{Declared, KeyChord, Keymap};
use super::engine;
use crate::shared::Shared;
use crate::window::domain::Chord;
use crate::window::engine::{Bindings, Resolved};

/// Một lệnh. `focused`: gửi cho ô lệnh và module đang focus trước `owner`.
pub struct Spec {
    pub name: &'static str,
    pub keys: &'static str,
    pub owner: &'static str,
    pub focused: bool,
    pub aliases: &'static str,
}

const fn spec(
    name: &'static str,
    keys: &'static str,
    owner: &'static str,
    focused: bool,
    aliases: &'static str,
) -> Spec {
    Spec { name, keys, owner, focused, aliases }
}

impl Spec {
    /// Tên lệnh theo ngôn ngữ đang chọn. Bảng chữ nằm trong `keymap/lang`, khóa là `c.<tên lệnh>`.
    pub fn title(&self) -> &'static str {
        translate(&format!("keymap.command.{}", self.name)).unwrap_or(self.name)
    }
}

/// Thứ tự ở đây là thứ tự trên trang phím tắt.
pub const COMMANDS: &[Spec] = &[
    spec("file.save", "ctrl+s", "file_view", false, ""),
    spec("file.new", "ctrl+n", "explorer", false, ""),
    spec("file.untitled", "ctrl+alt+n", "file_view", false, ""),
    spec("edit.addCaretAbove", "shift+alt+arrowup", "file_view", false, ""),
    spec("edit.addCaretBelow", "shift+alt+arrowdown", "file_view", false, ""),
    spec("edit.selectNextSame", "alt+j", "file_view", false, ""),
    spec("edit.duplicate", "ctrl+d", "file_view", false, ""),
    spec("find.select_all", "alt+enter", "find", false, ""),
    spec("view.preview", "ctrl+shift+v", "file_view", false, ""),
    spec("folder.new", "ctrl+shift+n", "explorer", false, ""),
    spec("app.quit", "ctrl+q", "unsaved_dialog", false, ""),
    spec("edit.undo", "ctrl+z", "file_view", true, ""),
    spec("edit.redo", "ctrl+y", "file_view", true, ""),
    spec("edit.copy", "ctrl+c", "file_view", true, ""),
    spec("edit.cut", "ctrl+x", "file_view", true, ""),
    spec("edit.selectAll", "ctrl+a", "file_view", true, ""),
    spec("navigate.back", "alt+arrowleft", "file_view", false, ""),
    spec("navigate.forward", "alt+arrowright", "file_view", false, ""),
    spec("language.definition", "f12", "file_view", true, ""),
    spec("completion.open", "ctrl+space", "file_view", true, ""),
    spec("edit.toggleComment", "ctrl+/", "file_view", true, ""),
    spec("find.open", "ctrl+f", "find", false, ""),
    spec("view.explorer", "alt+1", "explorer", false, "sidebar.toggle"),
    spec("explorer.follow", "ctrl+alt+e", "settings", false, ""),
    spec("view.search", "ctrl+shift+f", "folder_search", false, ""),
    spec("settings.open", "ctrl+,", "settings", false, ""),
    spec("terminal.open", "ctrl+`", "terminal", false, ""),
    spec("tab.next", "ctrl+tab", "tab_bar", false, ""),
    spec("tab.prev", "ctrl+shift+tab", "tab_bar", false, ""),
    spec("tab.close", "ctrl+w", "tab_bar", false, ""),
    spec("file.quickOpen", "ctrl+p", "quick_open", false, ""),
    spec("folder.open", "ctrl+o", "open_folder", false, ""),
    spec("folder.recent", "alt+r", "recent_folders", false, ""),
    spec("edit.replace", "ctrl+r", "replace", false, ""),
    spec("edit.replaceAll", "ctrl+alt+r", "replace", false, ""),
    spec("code.action", "ctrl+.", "code_action", false, ""),
];

pub fn find(name: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|command| command.name == name)
}

/// Bảng phím mặc định, lấy từ các entity `command` trong registry.
pub fn keymap_from(registry: &Registry) -> Keymap {
    let text = |value: Option<&Value>| match value {
        Some(Value::Text(text)) => text.clone(),
        _ => String::new(),
    };
    let commands: Vec<Declared> = registry
        .entities_of("command")
        .map(|entity| Declared {
            name: entity.id.identity_value.clone(),
            keys: text(entity.values.get("keys")),
            aliases: text(entity.values.get("aliases")),
        })
        .collect();
    Keymap::new(&commands)
}

/// Bảng phím đang dùng, chia sẻ giữa khung và trang cài đặt.
pub struct KeyState {
    pub keymap: Keymap,
    /// Lệnh đang chờ tổ hợp phím mới.
    pub capture: Option<&'static str>,
    /// Thư mục cấu hình. `None` khi không tìm thấy `HOME`.
    dir: Option<PathBuf>,
    bench: Shared,
}

pub type Keys = Rc<RefCell<KeyState>>;

impl KeyState {
    pub fn new(keymap: Keymap, dir: Option<PathBuf>, bench: Shared) -> Keys {
        Rc::new(RefCell::new(Self { keymap, capture: None, dir, bench }))
    }

    fn save(&self) {
        let written = match &self.dir {
            Some(dir) => engine::write_keybindings(dir, &self.keymap.overrides())
                .map_err(|error| tf("keymap.message.save_failed", &[&error.to_string()])),
            None => Err(t("notice.no_home").into()),
        };
        if let Err(error) = written {
            self.bench.borrow_mut().report(error);
        }
    }

    pub fn begin_capture(&mut self, command: &'static str) {
        self.capture = Some(command);
        self.bench.borrow_mut().other_key();
    }

    /// Bỏ phím đã gán cho `command` và trở về phím mặc định.
    pub fn reset(&mut self, command: &str) {
        self.keymap.reset(command);
        self.capture = None;
        self.save();
    }

    /// Tổ hợp vừa bấm thành phím mới của lệnh đang chờ. Lệnh mất phím thì được báo.
    fn bind(&mut self, command: &'static str, chord: KeyChord) {
        self.capture = None;
        if let Some(other) = self.keymap.rebind(command, chord.clone()) {
            let title = find(&other).map_or(other.clone(), |spec| spec.title().to_string());
            let message = tf("keymap.message.assigned", &[&chord.to_string(), &title]);
            self.bench.borrow_mut().report(message);
        }
        self.save();
    }
}

fn key_chord(chord: &Chord) -> KeyChord {
    KeyChord { ctrl: chord.ctrl, alt: chord.alt, shift: chord.shift, key: chord.key.clone() }
}

fn route(name: &str) -> Resolved {
    find(name).map_or(Resolved::Nothing, |spec| Resolved::Command {
        name: spec.name,
        owner: spec.owner,
        focused: spec.focused,
    })
}

pub struct KeyBindings(pub Keys);

impl Bindings for KeyBindings {
    fn takes(&self, chord: &Chord) -> bool {
        let state = self.0.borrow();
        state.capture.is_some() || state.keymap.lookup(&key_chord(chord)).is_some()
    }

    fn route(&self, name: &'static str) -> Resolved {
        route(name)
    }

    fn resolve(&mut self, chord: &Chord) -> Resolved {
        let mut state = self.0.borrow_mut();
        if let Some(command) = state.capture {
            state.bind(command, key_chord(chord));
            return Resolved::Done;
        }
        state.keymap.lookup(&key_chord(chord)).map_or(Resolved::Nothing, route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_names_are_unique() {
        for command in COMMANDS {
            assert_eq!(COMMANDS.iter().filter(|other| other.name == command.name).count(), 1, "{}", command.name);
        }
    }

    #[test]
    fn every_command_has_a_title_and_a_key_that_parses() {
        for command in COMMANDS {
            assert!(!command.title().is_empty());
            for keys in command.keys.split_whitespace() {
                assert!(KeyChord::parse(keys).is_ok(), "{keys}");
            }
        }
    }
}
