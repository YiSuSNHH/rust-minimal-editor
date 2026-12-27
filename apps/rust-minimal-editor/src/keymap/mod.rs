//! Lệnh và phím tắt.

mod domain;
pub mod engine;
mod service;

pub use domain::KeymapError;
#[cfg(test)]
pub use domain::{KeyChord, Keymap};
pub use service::{COMMANDS, KeyBindings, KeyState, Keys, keymap_from};

/// Bảng phím mặc định, cho test.
#[cfg(test)]
pub fn default_keymap() -> Keymap {
    keymap_from(&crate::window::catalog::registry(None).0)
}
