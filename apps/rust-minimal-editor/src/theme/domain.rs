//! Bảng màu GitHub Light Default: khai báo một lần, đọc ra `Palette`.

use eframe::egui::Color32;
use yisus_core_entity::{Value, Values};

/// (khóa attribute, màu). Tên hiện theo ngôn ngữ nằm trong `theme/lang`.
pub const COLORS: [(&str, &str); 15] = [
    ("background", "#ffffff"),
    ("ink", "#1f2328"),
    ("keyword", "#cf222e"),
    ("string", "#0a3069"),
    ("comment", "#59636e"),
    ("number", "#0550ae"),
    ("function", "#6639ba"),
    ("type", "#953800"),
    ("current_line", "#f6f8fa"),
    ("selection", "#b6e3ff"),
    ("selected_row", "#ddf4ff"),
    ("match", "#fdf6d8"),
    ("match_selected", "#9a6700"),
    ("error", "#d1242f"),
    ("warning", "#9a6700"),
];

pub struct Palette {
    pub background: Color32,
    pub ink: Color32,
    pub keyword: Color32,
    pub string: Color32,
    pub comment: Color32,
    pub number: Color32,
    pub function: Color32,
    pub type_name: Color32,
    pub current_line: Color32,
    pub selection: Color32,
    pub selected_row: Color32,
    pub found: Color32,
    pub match_selected: Color32,
    pub error: Color32,
    pub warning: Color32,
}

impl Palette {
    /// Đọc theo khóa. Thiếu hoặc sai thì dùng màu trong `COLORS`.
    pub fn read(values: &Values) -> Self {
        let color = |key: &str| {
            let written = match values.get(key) {
                Some(Value::Text(text)) => Color32::from_hex(text).ok(),
                _ => None,
            };
            let built_in = COLORS.iter().find(|color| color.0 == key).and_then(|color| Color32::from_hex(color.1).ok());
            written.or(built_in).unwrap_or(Color32::BLACK)
        };
        Self {
            background: color("background"),
            ink: color("ink"),
            keyword: color("keyword"),
            string: color("string"),
            comment: color("comment"),
            number: color("number"),
            function: color("function"),
            type_name: color("type"),
            current_line: color("current_line"),
            selection: color("selection"),
            selected_row: color("selected_row"),
            found: color("match"),
            match_selected: color("match_selected"),
            error: color("error"),
            warning: color("warning"),
        }
    }
}
