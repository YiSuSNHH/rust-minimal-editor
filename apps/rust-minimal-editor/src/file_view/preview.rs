//! Chế độ preview của tab: Markdown đã render, ảnh và SVG. Chỉ đọc, không nhận chữ gõ.
//! Markdown chỉ được phân tích lại khi nội dung đổi, và chỉ khối đang nhìn thấy mới được vẽ.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};
use editor::{Editor, Stamp};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::theme;

/// Một đoạn chữ trong khối, kèm kiểu.
#[derive(Clone, Debug, Default, PartialEq)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    link: bool,
}

/// Một khối của Markdown, vẽ từ trên xuống.
#[derive(Debug, PartialEq)]
enum Block {
    /// Đoạn, mục danh sách (`bullet`) hoặc tiêu đề (`size`).
    Text { spans: Vec<Span>, bullet: bool, size: Option<f32> },
    Code(String),
    Rule,
}

/// Nội dung đã phân tích thuộc về file nào, ở lần sửa nào.
#[derive(PartialEq)]
struct Source {
    path: PathBuf,
    revision: u64,
    stamp: Option<Stamp>,
}

struct Page {
    source: Source,
    blocks: Vec<Block>,
    /// Chiều cao đã đo của từng khối, đúng với `width` và `font`. Khối ngoài màn hình chỉ chừa chỗ.
    heights: Vec<Option<f32>>,
    width: f32,
    font: f32,
}

#[derive(Default)]
pub struct Preview {
    page: Option<Page>,
    /// Ảnh đang giữ trong bộ nhớ, để bỏ khi đổi ảnh hoặc khi file đổi.
    picture: Option<(String, Option<Stamp>)>,
    #[cfg(test)]
    parses: usize,
    #[cfg(test)]
    drawn: usize,
}

impl Preview {
    /// Bỏ mọi thứ đang giữ. Gọi khi tab đang chọn không ở chế độ preview.
    pub fn clear(&mut self, ctx: &egui::Context) {
        self.page = None;
        if let Some((uri, _)) = self.picture.take() {
            ctx.forget_image(&uri);
        }
    }

    /// Vẽ preview của file trong `editor`. Ảnh và SVG đọc từ đĩa; Markdown lấy từ văn bản đang mở.
    pub fn show(&mut self, ui: &mut egui::Ui, editor: &Editor) {
        let Some(path) = editor.path() else {
            return;
        };
        egui::ScrollArea::vertical().id_salt(path).auto_shrink(false).show(ui, |ui| {
            if is_markdown(path) {
                self.markdown(ui, path, editor);
            } else {
                self.image(ui, path, editor.stamp());
            }
        });
    }

    fn image(&mut self, ui: &mut egui::Ui, path: &Path, stamp: Option<&Stamp>) {
        let uri = format!("file://{}", path.display());
        let same = self.picture.as_ref().is_some_and(|(old, seen)| *old == uri && seen.as_ref() == stamp);
        if !same {
            self.clear(ui.ctx());
            ui.ctx().forget_image(&uri);
            self.picture = Some((uri.clone(), stamp.cloned()));
        }
        ui.add_space(8.0);
        ui.add(egui::Image::new(uri).max_width(ui.available_width()));
    }

    fn markdown(&mut self, ui: &mut egui::Ui, path: &Path, editor: &Editor) {
        let document = editor.document();
        let source = Source { path: path.to_path_buf(), revision: document.revision(), stamp: editor.stamp().cloned() };
        if self.page.as_ref().is_none_or(|page| page.source != source) {
            self.clear(ui.ctx());
            #[cfg(test)]
            {
                self.parses += 1;
            }
            let blocks = parse(&document.to_text());
            let heights = vec![None; blocks.len()];
            self.page = Some(Page { source, blocks, heights, width: 0.0, font: 0.0 });
        }
        let Some(page) = self.page.as_mut() else {
            return;
        };
        let (width, font) = (ui.available_width(), theme::font().size);
        if page.width != width || page.font != font {
            page.heights.fill(None);
            (page.width, page.font) = (width, font);
        }
        #[cfg(test)]
        {
            self.drawn = 0;
        }
        ui.add_space(8.0);
        let clip = ui.clip_rect();
        for (index, (block, height)) in page.blocks.iter().zip(&mut page.heights).enumerate() {
            let top = ui.cursor().top();
            if let Some(height) = *height
                && (top + height < clip.top() || top > clip.bottom())
            {
                ui.add_space(height);
                continue;
            }
            ui.push_id(index, |ui| draw(ui, block));
            *height = Some(ui.cursor().top() - top);
            #[cfg(test)]
            {
                self.drawn += 1;
            }
        }
    }
}

/// Đuôi file Markdown.
pub fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

/// Đổi mức tiêu đề thành cỡ chữ.
fn heading_size(level: HeadingLevel) -> f32 {
    match level {
        HeadingLevel::H1 => 26.0,
        HeadingLevel::H2 => 22.0,
        HeadingLevel::H3 => 19.0,
        _ => 16.0,
    }
}

/// Tách Markdown thành khối: tiêu đề, đoạn, mục danh sách, khối mã, đường kẻ. Liên kết chỉ hiện chữ.
fn parse(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut style = Span::default();
    let mut code_block: Option<String> = None;
    let mut size: Option<f32> = None;
    let mut bullet = false;
    let flush = |blocks: &mut Vec<Block>, spans: &mut Vec<Span>, bullet: &mut bool, size: Option<f32>| {
        if !spans.is_empty() || *bullet {
            blocks.push(Block::Text { spans: std::mem::take(spans), bullet: std::mem::take(bullet), size });
        }
    };
    for event in Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => size = Some(heading_size(level)),
            Event::End(TagEnd::Heading(_)) => flush(&mut blocks, &mut spans, &mut bullet, size.take()),
            Event::Start(Tag::Item) => {
                // Mục con nằm trong mục cha: chữ của mục cha phải ra trước.
                flush(&mut blocks, &mut spans, &mut bullet, None);
                bullet = true;
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item) | Event::HardBreak => {
                flush(&mut blocks, &mut spans, &mut bullet, size);
            }
            Event::Start(Tag::CodeBlock(_)) => {
                flush(&mut blocks, &mut spans, &mut bullet, None);
                code_block = Some(String::new());
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(code) = code_block.take() {
                    blocks.push(Block::Code(code.trim_end_matches('\n').to_string()));
                }
            }
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::Start(Tag::Strong) => style.bold = true,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::Start(Tag::Link { .. }) => style.link = true,
            Event::End(TagEnd::Link) => style.link = false,
            Event::Text(part) => match code_block.as_mut() {
                Some(code) => code.push_str(&part),
                None => spans.push(Span { text: part.to_string(), ..style.clone() }),
            },
            Event::Code(part) => spans.push(Span { text: part.to_string(), code: true, ..style.clone() }),
            Event::SoftBreak => spans.push(Span { text: " ".into(), ..style.clone() }),
            Event::Rule => {
                flush(&mut blocks, &mut spans, &mut bullet, None);
                blocks.push(Block::Rule);
            }
            _ => {}
        }
    }
    flush(&mut blocks, &mut spans, &mut bullet, None);
    blocks
}

fn draw(ui: &mut egui::Ui, block: &Block) {
    match block {
        Block::Rule => {
            ui.separator();
        }
        Block::Code(code) => {
            ui.add_space(4.0);
            egui::Frame::new().fill(theme::palette().current_line).inner_margin(8.0).show(ui, |ui| {
                ui.label(RichText::new(code).monospace().color(theme::palette().ink));
            });
            ui.add_space(4.0);
        }
        Block::Text { spans, bullet, size } => {
            ui.horizontal_wrapped(|ui| {
                if *bullet {
                    ui.label("•  ");
                }
                for span in spans {
                    ui.label(rich(span, *size));
                }
            });
            ui.add_space(4.0);
        }
    }
}

fn rich(span: &Span, size: Option<f32>) -> RichText {
    let mut rich = RichText::new(&span.text);
    if let Some(size) = size {
        rich = rich.size(size).strong();
    }
    if span.bold {
        rich = rich.strong();
    }
    if span.italic {
        rich = rich.italics();
    }
    if span.code {
        rich = rich.monospace();
    }
    if span.link {
        rich = rich.color(theme::palette().keyword).underline();
    }
    rich
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_view::{FileView, NAME};
    use crate::testing::{App, text_at};
    use eframe::egui::{Event as UiEvent, Modifiers, MouseWheelUnit, TextureId, TouchPhase, pos2, vec2};

    /// Mở file có nội dung `text` ở chế độ preview.
    fn preview_of(tag: &str, text: &str) -> App {
        let mut app = App::file(tag, "a.md");
        app.input(crate::window::domain::Input::Paste(text.into()));
        app.press("ctrl+shift+v");
        app
    }

    fn state(app: &App) -> &Preview {
        app.module::<FileView>(NAME).preview()
    }

    #[test]
    fn only_markdown_files_are_rendered_as_text() {
        assert!(is_markdown(Path::new("docs/README.MD")));
        assert!(is_markdown(Path::new("notes.markdown")));
        assert!(!is_markdown(Path::new("logo.svg")));
    }

    #[test]
    fn markdown_splits_into_blocks_and_a_nested_item_stays_apart_from_its_parent() {
        let blocks = parse("# T\n\none **two**\n\n- a\n  - b\n\n```\nx\n```\n\n---\n");
        let text = |spans: &[&str], bullet, size| Block::Text {
            spans: spans.iter().map(|s| Span { text: (*s).into(), bold: *s == "two", ..Span::default() }).collect(),
            bullet,
            size,
        };
        assert_eq!(
            blocks,
            [
                text(&["T"], false, Some(26.0)),
                text(&["one ", "two"], false, None),
                text(&["a"], true, None),
                text(&["b"], true, None),
                Block::Code("x".into()),
                Block::Rule,
            ]
        );
    }

    #[test]
    fn markdown_is_parsed_once_until_the_text_changes() {
        let mut app = preview_of("preview-cache", "one\n\n");
        for _ in 0..5 {
            app.draw(Vec::new());
        }
        assert_eq!(state(&app).parses, 1);
        app.press("ctrl+shift+v");
        app.draw(Vec::new());
        assert!(state(&app).page.is_none(), "về văn bản thì không giữ bản phân tích");
        app.input(crate::window::domain::Input::Paste("fresh\n\n".into()));
        app.press("ctrl+shift+v");
        app.draw(Vec::new());
        assert!(text_at(&app.draw(Vec::new()), "fresh").is_some());
    }

    #[test]
    fn a_long_page_draws_only_what_is_visible_and_scrolls_to_the_end() {
        let text: String = (0..2000).map(|n| format!("line{n}\n\n")).collect();
        let mut app = preview_of("preview-long", &text);
        app.draw(Vec::new());
        app.draw(Vec::new());
        assert!(state(&app).drawn < 100, "{}", state(&app).drawn);
        app.draw(vec![UiEvent::PointerMoved(pos2(600.0, 300.0))]);
        app.draw(vec![UiEvent::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, -1.0e6),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..200 {
            app.draw(Vec::new());
        }
        assert!(text_at(&app.draw(Vec::new()), "line1999").is_some());
        assert!(state(&app).drawn < 100);
    }

    #[test]
    fn real_pictures_open_in_preview_and_cannot_be_overwritten() {
        for ext in ["png", "jpg", "gif", "webp", "bmp"] {
            let mut app = App::folder("picture");
            let path = app.dir.join(format!("ảnh 1.{ext}"));
            image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30])).save(&path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            app.gui.bench.borrow_mut().open_path(path.clone());
            assert_eq!(app.path(), Some(path.clone()), "{ext}: {}", app.message());
            assert_eq!(app.gui.bench.borrow().view(), editor::ViewKind::Preview);
            // Ảnh được đọc và giải mã ở luồng khác, nên chờ vài khung hình.
            let mut shown = false;
            for _ in 0..200 {
                let output = app.draw(Vec::new());
                shown |= output.textures_delta.set.iter().any(|(id, _)| *id != TextureId::default());
                if shown {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(shown, "{ext} không vẽ được");
            app.input(crate::window::domain::Input::Text("x".into()));
            assert!(app.message().contains(crate::i18n::t("notice.picture_only")), "{}", app.message());
            app.press("ctrl+shift+v");
            assert_eq!(app.gui.bench.borrow().view(), editor::ViewKind::Preview);
            app.press("ctrl+s");
            app.press("ctrl+s");
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "{ext} bị ghi đè");
        }
    }

    /// Đo thời gian một khung hình: `cargo test --release preview_frame_time -- --ignored --nocapture`.
    #[test]
    #[ignore = "đo hiệu năng, chạy tay"]
    fn preview_frame_time() {
        let text = "alpha **beta** gamma\n\n".repeat(20_000);
        let mut app = preview_of("preview-time", &text);
        let start = std::time::Instant::now();
        app.draw(Vec::new());
        println!("khung đầu: {:?}", start.elapsed());
        app.draw(Vec::new());
        let start = std::time::Instant::now();
        for _ in 0..10 {
            app.draw(Vec::new());
        }
        println!("khung sau ({} KB): {:?}", text.len() / 1024, start.elapsed() / 10);
    }
}
