//! Màu, font chữ đều nét và cỡ chữ đang dùng.

use std::cell::OnceCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};
use editor::Tok;
use yisus_core_entity::{EntityId, Registry, Values};

use super::domain::Palette;
use super::engine;
use crate::window::engine::Module;

pub const NAME: &str = "theme";

static PALETTE: OnceLock<Palette> = OnceLock::new();

/// Đọc bảng màu `github-light` từ registry. Chỉ lần đầu có tác dụng.
pub fn load(registry: &Registry) {
    if let Ok(values) = registry.resolved(&EntityId::new("color-theme", "github-light")) {
        let _ = PALETTE.set(Palette::read(&values));
    }
}

pub fn palette() -> &'static Palette {
    PALETTE.get_or_init(|| Palette::read(&Values::new()))
}

/// Cho trang cài đặt biết máy có những font đơn cách nào, tải một lần khi cần.
#[derive(Default)]
pub struct Theme {
    families: OnceCell<Vec<String>>,
}

impl Module for Theme {
    fn suggestions(&self, key: &str) -> Option<Vec<String>> {
        (key == "appearance.font_family").then(|| self.families.get_or_init(engine::monospace_families).clone())
    }
}

const BOLD: &str = "bold";
const DEFAULT_SIZE: u32 = 15;

/// Cỡ chữ đang dùng, đặt bởi `install`. Mọi `font()` trong view đọc giá trị này.
static SIZE: AtomicU32 = AtomicU32::new(DEFAULT_SIZE);

pub fn font() -> FontId {
    FontId::new(SIZE.load(Ordering::Relaxed) as f32, FontFamily::Monospace)
}

pub fn bold_font() -> FontId {
    FontId::new(SIZE.load(Ordering::Relaxed) as f32, FontFamily::Name(BOLD.into()))
}

/// JetBrains Mono đi kèm app, để máy nào cũng đủ chữ tiếng Việt. Giấy phép ở `fonts/OFL.txt`.
const REGULAR_FONT: &[u8] = include_bytes!("../../fonts/JetBrainsMono-Regular.ttf");
const BOLD_FONT: &[u8] = include_bytes!("../../fonts/JetBrainsMono-Bold.ttf");

/// Đặt font và cỡ chữ theo cài đặt. Font không tìm thấy thì dùng JetBrains Mono đi kèm.
pub fn install(ctx: &egui::Context, family: &str, size: u8) {
    SIZE.store(u32::from(size), Ordering::Relaxed);
    let mut fonts = FontDefinitions::default();
    let data = |bold: bool, bundled: &'static [u8]| {
        let family = family.trim();
        let chosen = if family.is_empty() { None } else { engine::font_file(family, bold) };
        let bytes = chosen.and_then(|path| std::fs::read(path).ok());
        Arc::new(bytes.map_or_else(|| FontData::from_static(bundled), FontData::from_owned))
    };
    fonts.font_data.insert("main".into(), data(false, REGULAR_FONT));
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        fonts.families.entry(family).or_default().insert(0, "main".into());
    }
    let mut bold = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    fonts.font_data.insert("main-bold".into(), data(true, BOLD_FONT));
    bold.insert(0, "main-bold".into());
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        style.visuals.panel_fill = palette().background;
        style.visuals.override_text_color = Some(palette().ink);
    });
}

pub fn token(tok: Tok) -> (Color32, FontId) {
    let palette = palette();
    let color = match tok {
        Tok::Plain => palette.ink,
        Tok::Keyword => palette.keyword,
        Tok::Str => palette.string,
        Tok::Comment => palette.comment,
        Tok::Number | Tok::Code | Tok::Heading => palette.number,
        Tok::Func => palette.function,
        Tok::Type => palette.type_name,
    };
    let font = if tok == Tok::Heading { bold_font() } else { font() };
    (color, font)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_font_has_every_vietnamese_letter() {
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput::default());
        install(&ctx, "", 15);
        let _ = ctx.end_pass();
        ctx.begin_pass(egui::RawInput::default());
        for font in [font(), bold_font()] {
            let letters = "ăâđêôơưàảãáạằẳẵắặầẩẫấậèẻẽéẹềểễếệìỉĩíịòỏõóọồổỗốộờởỡớợùủũúụừửữứựỳỷỹýỵ";
            assert!(ctx.fonts_mut(|f| f.has_glyphs(&font, letters)), "{font:?}");
        }
        let _ = ctx.end_pass();
    }
}
