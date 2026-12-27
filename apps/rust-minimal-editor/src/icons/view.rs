//! Vẽ icon SVG. Mỗi file chỉ dựng hình một lần cho mỗi cỡ, rồi giữ texture trong egui.

use std::path::Path;

use eframe::egui::{self, Color32, Id, Painter, Rect, TextureHandle, pos2};

/// Vẽ icon vào `rect`. Trả `false` khi file không đọc được hoặc không phải SVG, để nơi gọi dùng ký hiệu chữ.
pub fn paint(painter: &Painter, rect: Rect, path: &Path) -> bool {
    let pixels = (rect.width() * painter.ctx().pixels_per_point()).round().max(1.0) as u32;
    let id = Id::new(("icon", path, pixels));
    // `None` đã lưu nghĩa là file hỏng, không thử lại mỗi khung hình.
    let known = painter.ctx().data(|data| data.get_temp::<Option<TextureHandle>>(id));
    let texture = known.unwrap_or_else(|| {
        let texture = load(painter.ctx(), path, pixels);
        painter.ctx().data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    let Some(texture) = texture else {
        return false;
    };
    painter.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    true
}

fn load(ctx: &egui::Context, path: &Path, pixels: u32) -> Option<TextureHandle> {
    let bytes = std::fs::read(path).ok()?;
    let hint = egui::SizeHint::Size { width: pixels, height: pixels, maintain_aspect_ratio: true };
    let image = egui_extras::image::load_svg_bytes_with_size(&bytes, hint, &Default::default()).ok()?;
    Some(ctx.load_texture(path.to_string_lossy(), image, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vẽ một khung hình, trả kết quả của `paint` và số ảnh thật sự có trên màn hình.
    fn painted(name: &str, content: &str) -> (bool, usize) {
        let file = std::env::temp_dir().join(format!("yisus-svg-{}-{name}", std::process::id()));
        std::fs::write(&file, content).unwrap();
        let mut done = false;
        let output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            done = paint(ui.painter(), Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(16.0, 16.0)), &file);
        });
        (done, output.textures_delta.set.iter().filter(|(_, delta)| delta.image.size() == [16, 16]).count())
    }

    #[test]
    fn an_svg_becomes_a_picture_and_a_broken_one_is_refused() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#f00" d="M0 0h24v24H0z"/></svg>"##;
        assert_eq!(painted("good.svg", svg), (true, 1));
        assert_eq!(painted("bad.svg", "không phải svg"), (false, 0));
    }

    /// Chạy tay với bộ thật: `YISUS_ICONS=<thư mục icons> cargo test every_icon -- --ignored`.
    #[test]
    #[ignore = "cần bộ icon cài trên máy"]
    fn every_icon_of_an_installed_theme_can_be_drawn() {
        let ctx = egui::Context::default();
        let dir = std::env::var("YISUS_ICONS").unwrap();
        let files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();
        let bad: Vec<_> = files.iter().filter(|file| load(&ctx, file, 16).is_none()).collect();
        assert!(!files.is_empty() && bad.is_empty(), "{} hỏng: {bad:?}", bad.len());
    }
}
