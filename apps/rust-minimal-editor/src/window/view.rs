//! Phần vẽ của khung: thứ tự vẽ các ổ, dàn chữ một dòng, ô gõ và vị trí bộ gõ.
//! Mọi ô gõ phải dùng `text_field` hoặc `set_ime`, nếu không bộ gõ sẽ không bật.

/// Các ổ của cửa sổ theo thứ tự vẽ. Thanh dưới vẽ trước nên nằm dưới cùng, hộp nổi vẽ sau cùng.
pub const DRAW_ORDER: [&str; 6] = ["bottom", "left", "right", "top", "center", "float"];

/// Ổ đầu tiên của cửa sổ phải vẽ trước. `center` luôn có mặt.
pub fn is_window_slot(name: &str) -> bool {
    DRAW_ORDER.contains(&name)
}

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::epaint::text::cursor::CCursor;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Frame, Galley, Margin, Pos2, Rect, Sense, Stroke, pos2, vec2};
use editor::{Lang, tokenize};

use crate::theme;

const TAB_STOP: usize = 8;
/// Dòng dài hơn mức này chỉ dàn phần đang thấy, vị trí ngoài phần đó tính theo bề rộng một ô.
const LONG_LINE: usize = 2_000;
/// Dòng dài hơn mức này không tô màu.
const PLAIN_LINE: usize = 20_000;
/// Số ô dàn thêm ở hai bên phần đang thấy.
const OVERSCAN: usize = 100;
/// Một dòng đã dàn. `columns[c]` là vị trí hiển thị của ký tự thứ `c` trong văn bản.
pub struct Line {
    pub galley: Arc<Galley>,
    columns: Vec<usize>,
    /// Các vị trí hiển thị có trong `galley`. Dòng ngắn thì là cả dòng.
    shaped: Range<usize>,
    /// Bề rộng một ô, dùng cho phần không dàn.
    digit: f32,
}

impl Line {
    /// Khoảng cách từ đầu dòng tới phần đã dàn.
    pub fn lead(&self) -> f32 {
        self.shaped.start as f32 * self.digit
    }

    pub fn x(&self, col: usize) -> f32 {
        let index = self.columns[col.min(self.columns.len() - 1)];
        if self.shaped.start <= index && index <= self.shaped.end {
            self.lead() + self.galley.pos_from_cursor(CCursor::new(index - self.shaped.start)).min.x
        } else {
            index as f32 * self.digit
        }
    }

    pub fn col_at(&self, x: f32) -> usize {
        let at = vec2(x - self.lead(), self.galley.rect.center().y);
        let index = self.shaped.start + self.galley.cursor_from_pos(at).index.0;
        self.columns.partition_point(|&shown| shown <= index).saturating_sub(1)
    }
}

/// Gom các ký tự liền nhau cùng kiểu thành một đoạn để egui dàn ít việc hơn.
#[derive(Default)]
struct Builder {
    job: LayoutJob,
    run: String,
    format: Option<TextFormat>,
    /// Số ký tự đã hiện, tính cả chữ đang soạn và tab đã giãn.
    shown: usize,
    window: Range<usize>,
    /// Phần thật sự đã đưa vào `job`.
    shaped: Option<Range<usize>>,
}

impl Builder {
    fn push(&mut self, piece: &str, format: TextFormat) {
        let start = self.shown;
        self.shown += piece.chars().count();
        if !self.window.contains(&start) {
            return;
        }
        self.shaped.get_or_insert(start..start).end = self.shown;
        if self.format.as_ref() != Some(&format) {
            self.flush();
            self.format = Some(format);
        }
        self.run.push_str(piece);
    }

    fn compose(&mut self, text: &str) {
        let underline = Stroke::new(1.0, theme::palette().ink);
        self.push(text, TextFormat { font_id: theme::font(), color: theme::palette().ink, underline, ..Default::default() });
    }

    fn flush(&mut self) {
        if let Some(format) = self.format.take() {
            self.job.append(&self.run, 0.0, format);
            self.run.clear();
        }
    }
}

/// Những gì cần để dàn một dòng: nơi vẽ, bề rộng một ô và đoạn ngang đang thấy.
#[derive(Clone, Copy)]
pub struct Cell<'a> {
    pub painter: &'a egui::Painter,
    pub digit: f32,
    pub visible: (f32, f32),
}

/// Đổi một dòng thành chữ có màu. Tab giãn tới cột 8, ký tự điều khiển hiện dạng `^X`.
/// Chữ đang soạn của bộ gõ được chèn tại `preedit.0` và gạch chân. `inverted` là các ký tự
/// nằm trên nền đậm nên đổi sang chữ trắng.
pub fn layout(cell: Cell<'_>, lang: Lang, text: &str, preedit: Option<(usize, &str)>, inverted: &[bool]) -> Line {
    let tokens = tokenize(if text.len() > PLAIN_LINE { Lang::Plain } else { lang }, text);
    let window = if tokens.len() > LONG_LINE {
        let first = (cell.visible.0 / cell.digit).max(0.0) as usize;
        let last = (cell.visible.1 / cell.digit).max(0.0) as usize;
        first.saturating_sub(OVERSCAN)..last + OVERSCAN
    } else {
        0..usize::MAX
    };
    let mut builder = Builder { window, ..Default::default() };
    builder.job.wrap.max_width = f32::INFINITY;
    let mut columns = Vec::with_capacity(tokens.len() + 1);
    for (index, c) in text.chars().enumerate() {
        if let Some((at, composed)) = preedit
            && at == index
        {
            builder.compose(composed);
        }
        columns.push(builder.shown);
        if !builder.window.contains(&builder.shown) {
            builder.shown += match c {
                '\t' => TAB_STOP - builder.shown % TAB_STOP,
                _ if c.is_control() => 2,
                _ => 1,
            };
            continue;
        }
        let (mut color, font_id) = theme::token(tokens[index]);
        if inverted.get(index) == Some(&true) {
            color = theme::palette().background;
        }
        let format = TextFormat { font_id, color, ..Default::default() };
        if c == '\t' {
            builder.push(&" ".repeat(TAB_STOP - builder.shown % TAB_STOP), format);
        } else if c.is_control() {
            let symbol = char::from_u32((c as u32 ^ 0x40) & 0x7f).unwrap_or('?');
            builder.push(&format!("^{symbol}"), format);
        } else {
            builder.push(c.encode_utf8(&mut [0; 4]), format);
        }
    }
    if let Some((at, composed)) = preedit
        && at >= tokens.len()
    {
        builder.compose(composed);
    }
    columns.push(builder.shown);
    builder.flush();
    Line {
        galley: cell.painter.layout_job(builder.job),
        columns,
        shaped: builder.shaped.unwrap_or(0..0),
        digit: cell.digit,
    }
}

/// Báo cho bộ gõ vị trí con trỏ. Chỉ khi cửa sổ đang được chọn.
pub fn set_ime(ctx: &egui::Context, rect: Rect, cursor_rect: Rect) {
    if ctx.input(|i| i.focused) {
        ctx.output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput { rect, cursor_rect, should_interrupt_composition: false });
        });
    }
}

/// Dùng cho các ô một dòng (tìm, đặt tên): vẽ con trỏ sau chữ đã gõ và chữ đang soạn.
pub fn text_field(ui: &mut egui::Ui, label: &str, value: &str, preedit: &str) {
    let painter = ui.painter().clone();
    let digit = ui.ctx().fonts_mut(|f| f.glyph_width(&theme::font(), '0'));
    let cell = Cell { painter: &painter, digit, visible: (0.0, ui.available_width()) };
    let line = layout(cell, Lang::Plain, &format!("{label}{value}"), Some((usize::MAX, preedit)), &[]);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), line.galley.rect.height() + 4.0), Sense::hover());
    let at: Pos2 = pos2(rect.left(), rect.top() + 2.0);
    let end = line.galley.rect.width();
    painter.galley(at, Arc::clone(&line.galley), theme::palette().ink);
    let caret = Rect::from_min_size(pos2(at.x + end, at.y), vec2(2.0, line.galley.rect.height()));
    painter.rect_filled(caret, 0.0, theme::palette().ink);
    set_ime(ui.ctx(), rect, caret);
}

/// Khung của một ô lệnh ở đáy cửa sổ.
pub fn prompt_panel(ui: &mut egui::Ui, id: &'static str, content: impl FnOnce(&mut egui::Ui)) {
    egui::Panel::bottom(id)
        .frame(Frame::new().fill(theme::palette().background).inner_margin(Margin::symmetric(8, 3)))
        .show(ui, content);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_is_drawn_first_and_float_last() {
        assert_eq!(DRAW_ORDER.first(), Some(&"bottom"));
        assert_eq!(DRAW_ORDER.last(), Some(&"float"));
        assert!(DRAW_ORDER.iter().position(|s| *s == "center") > DRAW_ORDER.iter().position(|s| *s == "left"));
    }

    #[test]
    fn only_the_six_window_slots_are_known() {
        assert!(is_window_slot("center"));
        assert!(!is_window_slot("body"));
    }

    fn shaped(text: &str, preedit: Option<(usize, &str)>, scroll: f32) -> Line {
        let ctx = egui::Context::default();
        theme::install(&ctx, "", 15);
        ctx.begin_pass(egui::RawInput::default());
        let digit = ctx.fonts_mut(|f| f.glyph_width(&theme::font(), '0'));
        let painter = ctx.debug_painter();
        let line = layout(Cell { painter: &painter, digit, visible: (scroll, scroll + 800.0) }, Lang::Plain, text, preedit, &[]);
        let _ = ctx.end_pass();
        line
    }

    #[test]
    fn tab_and_control_characters_expand() {
        assert_eq!(shaped("a\tb\u{1}c", None, 0.0).columns, [0, 1, 8, 9, 11, 12]);
    }

    #[test]
    fn preedit_pushes_the_caret_after_itself() {
        assert_eq!(shaped("ab", Some((1, "xyz")), 0.0).columns, [0, 4, 5]);
        assert_eq!(shaped("ab", Some((2, "xyz")), 0.0).columns, [0, 1, 5]);
    }

    #[test]
    fn click_maps_back_to_the_same_column() {
        let line = shaped("a\ttiếng Việt", None, 0.0);
        for col in 0..line.columns.len() {
            assert_eq!(line.col_at(line.x(col) + 0.5), col, "cột {col}");
        }
    }

    #[test]
    fn long_line_shapes_only_the_visible_part() {
        let line = shaped(&"a".repeat(100_000), None, 400_000.0);
        assert!(line.shaped.len() < 1_000, "{:?}", line.shaped);
        let middle = line.shaped.start + 150;
        assert_eq!(line.col_at(line.x(middle) + 0.5), middle);
        assert!((line.x(middle) - middle as f32 * line.digit).abs() < 1.0);
    }
}
