//! Trạng thái ô thay (Ctrl+R): ô tìm, ô thay bằng, và ô đang gõ.

/// Ctrl+R: ô tìm và ô thay bằng. `on_with` cho biết đang gõ ô nào.
#[derive(Debug, Default)]
pub struct ReplaceState {
    pub find: String,
    pub with: String,
    pub on_with: bool,
}
