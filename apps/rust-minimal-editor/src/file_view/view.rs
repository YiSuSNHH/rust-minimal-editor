//! Vùng soạn thảo. Chỉ dàn chữ cho các dòng đang thấy nên file lớn vẫn nhẹ.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Align2, Event, Frame, PointerButton, Pos2, Rect, Sense, Vec2, pos2, vec2};
use editor::{
    Area, Axis, Completing, Divider, Input, MAX_CARETS, Matcher, Motion, Overlay, PaneId, Pos, SearchOptions, Session, Side, Tab, TabDrop, TabId, ViewKind,
};
use yisus_core_entity::{Value, Values};

use crate::document::engine::FileStore;
use crate::i18n::{t, tf};
use crate::language::{self, Hub};
use crate::shared::{Shared, follow_up};
use crate::window::view::{Cell, layout, set_ime};
use crate::{notice, tab_bar, theme};
use crate::window::domain::{self, Request};
use crate::window::engine::{Frame as ShellFrame, Module};

pub const NAME: &str = "file_view";

/// Chuột đi xa hơn mức này sau khi bấm thì là kéo để chọn.
const DRAG_DISTANCE: f32 = 4.0;
/// Hai lần bấm trong khoảng này (giây) và gần nhau là bấm đúp.
const DOUBLE_CLICK_SECS: f64 = 0.5;

/// Trạng thái ở khung trước. Chỉ kéo màn hình theo con trỏ khi nó đổi,
/// để cuộn bằng chuột không bị giật lại.
type Seen = (Option<PathBuf>, Pos, usize, Vec2);

/// Một điểm trong văn bản: dòng, và khoảng cách từ mép trái của chữ.
type Spot = (usize, f32);

/// Trạng thái vẽ của một tab. Đi theo tab khi tab được chuyển sang ô khác.
#[derive(Default)]
struct EditorView {
    scroll: Vec2,
    seen: Option<Seen>,
    page: usize,
    /// Điểm bấm chuột khi đang giữ nút trong vùng soạn thảo.
    press: Option<Pos2>,
    /// Đang kéo Shift+Alt để bôi khối: điểm bắt đầu và điểm đã áp gần nhất.
    block: Option<(Spot, Spot)>,
    /// Lần bấm trước: thời điểm và vị trí, để nhận bấm đúp.
    last_click: Option<(f64, Pos2)>,
    /// Bộ tìm đã dựng cho từ khóa và tùy chọn đang tô. Dựng lại tốn hơn tìm, nên chỉ làm khi chúng đổi.
    matcher: Option<Highlight>,
}

/// Từ khóa, tùy chọn và bộ tìm. `None` khi không có từ khóa hoặc regex sai cú pháp.
type Highlight = (String, SearchOptions, Option<Matcher>);

impl EditorView {
    /// Số dòng của một trang, dùng cho PageUp và PageDown.
    fn page(&self) -> usize {
        self.page.max(1)
    }

    /// Vẽ tab thứ `index`. `focused`: văn bản đang nhận phím.
    /// Tab không thuộc ô đang chọn chỉ được vẽ và cuộn; bấm vào ô thì ô đó đã được chọn trước khi vẽ.
    #[allow(clippy::too_many_arguments)]
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        bench: &mut Session<FileStore>,
        index: usize,
        hub: &mut Hub,
        prefs: Prefs,
        preedit: &str,
        focused: bool,
    ) {
        // Chỗ trống: không có văn bản để vẽ, hiện trang mở đầu.
        if bench.is_blank() {
            let root = bench.root().to_path_buf();
            crate::start_page::show(ui, &root);
            return;
        }
        let active = index == bench.tabs().active_index();
        let focused = focused && active;
        let rect = ui.available_rect_before_wrap();
        // `CLICK | DRAG` không nhận focus của egui, nên Tab và bộ gõ không bị chuyển đi.
        let response = ui.allocate_rect(rect, Sense::CLICK | Sense::DRAG);
        let painter = ui.painter_at(rect);
        let font = theme::font();
        let (row, digit) = ui.ctx().fonts_mut(|f| (f.row_height(&font).round() + 2.0, f.glyph_width(&font, '0')));
        // Không hiện số dòng thì chỉ giữ một ô lề để chữ không sát mép.
        let gutter = if prefs.line_numbers {
            digit * (tab_at(bench, index).editor().document().line_count().to_string().len().max(3) + 2) as f32
        } else {
            digit
        };
        let text_left = rect.left() + gutter;
        let text_width = (rect.width() - gutter - digit).max(digit);
        self.page = ((rect.height() / row) as usize).saturating_sub(1);

        let cell = |scroll: f32| Cell { painter: &painter, digit, visible: (scroll, scroll + text_width) };
        // Ctrl+bấm: nhảy tới khai báo của chỗ vừa bấm (ADR 0022).
        if !active {
            self.press = None;
        } else if self.pointer(ui, bench, &response, cell(self.scroll.x), row, text_left) {
            Self::ask_definition(bench, hub);
        }

        if response.contains_pointer() {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta());
        }

        let tab = tab_at(bench, index);
        let document = tab.editor().document();
        let cursor = document.cursor();
        let lang = tab.lang();
        let composing = (!preedit.is_empty() && focused && matches!(bench.overlay(), Overlay::None))
            .then_some((cursor.col, preedit));
        let cursor_scroll = self.scroll.x;
        let cursor_line = layout(cell(self.scroll.x), lang, document.line(cursor.line), composing, &[]);
        let after_preedit = cursor_line.x(cursor.col);

        let state = (tab.editor().path().map(PathBuf::from), cursor, document.line_count(), rect.size());
        if self.seen.as_ref() != Some(&state) || composing.is_some() {
            if self.seen.as_ref().is_none_or(|seen| seen.0 != state.0) {
                self.scroll = Vec2::ZERO;
            }
            let top = cursor.line as f32 * row;
            self.scroll.y = self.scroll.y.min(top).max(top + row - rect.height());
            self.scroll.x = self.scroll.x.min(after_preedit).max(after_preedit - text_width);
            if after_preedit <= text_width {
                self.scroll.x = 0.0;
            }
            self.seen = Some(state);
        }
        self.scroll.x = self.scroll.x.max(0.0);
        self.scroll.y = self.scroll.y.clamp(0.0, (document.line_count() - 1) as f32 * row);

        // Ô tìm chỉ tìm trong tab đang chọn.
        let (query, options) = if active { bench.highlight() } else { ("", SearchOptions::default()) };
        // Regex sai cú pháp thì không tô gì, ô tìm đã báo lỗi.
        if self.matcher.as_ref().is_none_or(|(old, with, _)| old != query || *with != options) {
            let built = (!query.is_empty()).then(|| Matcher::new(query, options).ok()).flatten();
            self.matcher = Some((query.to_string(), options, built));
        }
        let matcher = self.matcher.as_ref().and_then(|(_, _, matcher)| matcher.as_ref());
        let selection = document.selection();
        // Vùng chọn của các con trỏ phụ (ADR 0024) vẽ cùng vùng chọn chính.
        let extra_selections: Vec<(Pos, Pos)> = document
            .extra_carets()
            .iter()
            .filter_map(|caret| caret.anchor.filter(|anchor| *anchor != caret.cursor).map(|anchor| (anchor.min(caret.cursor), anchor.max(caret.cursor))))
            .collect();
        let first = (self.scroll.y / row) as usize;
        let last = (first + (rect.height() / row) as usize + 2).min(document.line_count());
        let origin = pos2(text_left - self.scroll.x, rect.top() - self.scroll.y);
        let text_painter = painter.with_clip_rect(Rect::from_min_max(pos2(text_left, rect.top()), rect.max));

        let found = tab.editor().path().map_or(&[][..], |path| hub.languages.diagnostics(path));
        let hover = response.hover_pos().filter(|_| !response.dragged());
        // Giữ Ctrl và chuột trên một từ: gạch chân từ đó, như một liên kết tới khai báo.
        let link_hover = if ui.input(|i| i.modifiers.ctrl) { hover } else { None };
        let mut message = None;

        for line_index in first..last {
            let y = origin.y + line_index as f32 * row;
            let band = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), row));
            if line_index == cursor.line && selection.is_none() && prefs.highlight_line && active {
                painter.rect_filled(band, 0.0, theme::palette().current_line);
            }
            let text = document.line(line_index);
            let matches = matcher.map_or_else(Vec::new, |matcher| matcher.find(text));
            let mut inverted = vec![false; if matches.is_empty() { 0 } else { text.chars().count() }];
            let current = |start: usize| line_index == cursor.line && start == cursor.col;
            for &(start, end) in &matches {
                if current(start) {
                    inverted[start..end].fill(true);
                }
            }
            // Dòng con trỏ đã dàn ở trên, dùng lại nếu chưa cuộn ngang.
            let fresh;
            let line = if line_index == cursor.line && cursor_scroll == self.scroll.x && matches.is_empty() {
                &cursor_line
            } else {
                fresh = layout(cell(self.scroll.x), lang, text, composing.filter(|_| line_index == cursor.line), &inverted);
                &fresh
            };
            let span = |from: f32, to: f32| Rect::from_min_max(pos2(origin.x + from, y), pos2(origin.x + to, y + row));
            for &(start, end) in &matches {
                let color = if current(start) { theme::palette().match_selected } else { theme::palette().found };
                text_painter.rect_filled(span(line.x(start), line.x(end)), 2.0, color);
            }
            if let Some(at) = link_hover
                && at.y >= origin.y
                && ((at.y - origin.y) / row).floor() as usize == line_index
                && let Some((from, to)) = document.word_at(Pos { line: line_index, col: line.col_at(at.x - origin.x) })
            {
                let under = span(line.x(from.col), line.x(to.col));
                text_painter.hline(under.x_range(), under.bottom() - 1.5, egui::Stroke::new(1.5, theme::palette().keyword));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            for (start, end) in selection.into_iter().chain(extra_selections.iter().copied()) {
                if !(start.line..=end.line).contains(&line_index) {
                    continue;
                }
                let from = if line_index == start.line { line.x(start.col) } else { 0.0 };
                // Dòng được chọn cả ký tự xuống dòng thì kéo nền thêm một ô.
                let to = if line_index == end.line { line.x(end.col) } else { line.x(usize::MAX) + digit };
                text_painter.rect_filled(span(from, to), 0.0, theme::palette().selection);
            }
            let offset = (row - line.galley.rect.height()) / 2.0;
            text_painter.galley(pos2(origin.x + line.lead(), y + offset), Arc::clone(&line.galley), theme::palette().ink);
            // Gạch chân lỗi; lỗi vẽ sau nên đè cảnh báo.
            let mut here: Vec<_> = found.iter().filter(|d| (d.start.line..=d.end.line).contains(&line_index)).collect();
            here.sort_by_key(|d| d.error);
            for diagnostic in here {
                let from = if line_index == diagnostic.start.line { line.x(diagnostic.start.col) } else { 0.0 };
                let to = if line_index == diagnostic.end.line { line.x(diagnostic.end.col) } else { line.x(usize::MAX) };
                let under = span(from, to.max(from + digit));
                let color = if diagnostic.error { theme::palette().error } else { theme::palette().number };
                text_painter.hline(under.x_range(), under.bottom() - 1.5, egui::Stroke::new(1.5, color));
                if hover.is_some_and(|at| under.contains(at)) {
                    message = Some(diagnostic.message.clone());
                }
            }
            if prefs.line_numbers {
                painter.text(
                    pos2(text_left - digit, y + row / 2.0),
                    Align2::RIGHT_CENTER,
                    line_index + 1,
                    font.clone(),
                    if line_index == cursor.line { theme::palette().ink } else { theme::palette().comment },
                );
            }
        }

        let at = pos2(origin.x + after_preedit, origin.y + cursor.line as f32 * row);
        if active {
            hub.cursor = Some(Rect::from_min_size(at, vec2(2.0, row)));
        }
        // Con trỏ phụ: một thanh mỏng ở mỗi vị trí đang hiện.
        for caret in document.extra_carets() {
            if !(first..last).contains(&caret.cursor.line) {
                continue;
            }
            let x = layout(cell(self.scroll.x), lang, document.line(caret.cursor.line), None, &[]).x(caret.cursor.col);
            let at = pos2(origin.x + x, origin.y + caret.cursor.line as f32 * row);
            painter.rect_filled(Rect::from_min_size(at, vec2(2.0, row)), 0.0, theme::palette().ink);
        }
        if let (Some(message), Some(pointer)) = (message, hover) {
            let layer = egui::LayerId::new(egui::Order::Tooltip, response.id.with("diagnostic"));
            let over = ui.ctx().layer_painter(layer);
            let text = over.layout(message, font.clone(), theme::palette().ink, rect.width().min(520.0));
            let corner = pointer + vec2(12.0, 16.0);
            let back = Rect::from_min_size(corner, text.size()).expand(6.0);
            over.rect_filled(back, 4.0, theme::palette().current_line);
            over.rect_stroke(back, 4.0, egui::Stroke::new(1.0, theme::palette().comment), egui::StrokeKind::Outside);
            over.galley(corner, text, theme::palette().ink);
        }

        if focused && matches!(bench.overlay(), Overlay::None) {
            let caret = Rect::from_min_size(at, vec2(2.0, row));
            text_painter.rect_filled(caret, 0.0, theme::palette().ink);
            set_ime(ui.ctx(), rect, caret);
        }
    }

    /// Hỏi khai báo của ký hiệu dưới con trỏ (F12 hoặc Ctrl+bấm). Không có server đang chạy thì báo.
    fn ask_definition(bench: &mut Session<FileStore>, hub: &mut Hub) {
        let Some(path) = bench.editor().path().map(Path::to_path_buf) else {
            bench.report(t("language.no_server"));
            return;
        };
        let at = bench.editor().document().cursor();
        let asked = {
            let documents = bench.documents();
            hub.languages.define(&documents, &path, at)
        };
        if !asked {
            bench.report(t("language.no_server"));
        }
    }

    /// Chọn khối chữ nhật giữa hai điểm (dòng, khoảng cách ngang): mỗi dòng một con trỏ, con trỏ chính ở dòng `to`.
    /// Dòng không đủ dài để chạm khối thì bỏ qua.
    fn select_block(bench: &mut Session<FileStore>, cell: Cell<'_>, from: Spot, to: Spot) {
        let count = from.0.abs_diff(to.0) + 1;
        let left = from.1.min(to.1) - cell.digit / 2.0;
        let mut carets: Vec<(Pos, Pos)> = (0..count.min(MAX_CARETS))
            .filter_map(|step| {
                let line = if to.0 >= from.0 { from.0 + step } else { from.0 - step };
                let shaped = layout(cell, bench.lang(), bench.editor().document().line(line), None, &[]);
                let at = |x: f32| Pos { line, col: shaped.col_at(x) };
                (shaped.x(usize::MAX) >= left).then(|| (at(from.1), at(to.1)))
            })
            .collect();
        carets.reverse();
        bench.select_block(&carets);
        if count > MAX_CARETS {
            bench.notify(editor::Notice::CaretsFull(MAX_CARETS));
        }
    }

    /// Trả `true` khi vừa Ctrl+bấm, để khung hỏi khai báo (cần `hub`, mà `pointer` không giữ).
    fn pointer(
        &mut self,
        ui: &egui::Ui,
        bench: &mut Session<FileStore>,
        response: &egui::Response,
        cell: Cell<'_>,
        row: f32,
        text_left: f32,
    ) -> bool {
        let mut ctrl_click = false;
        // Bấm, kéo và thả có thể nằm gọn trong một khung hình, nên lấy điểm bấm từ sự kiện.
        let pressed = ui.input(|i| {
            i.events.iter().find_map(|event| match event {
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers } => {
                    Some((*pos, modifiers.shift, modifiers.ctrl, modifiers.alt))
                }
                _ => None,
            })
        });
        let scroll = self.scroll;
        let locate = |at: Pos2, bench: &Session<FileStore>| {
            let document = bench.editor().document();
            let line = ((at.y - response.rect.top() + scroll.y) / row).max(0.0) as usize;
            let line = line.min(document.line_count() - 1);
            let shaped = layout(cell, bench.lang(), document.line(line), None, &[]);
            Pos { line, col: shaped.col_at(at.x - text_left + scroll.x) }
        };
        // Điểm trong văn bản: dòng và khoảng cách từ mép trái của chữ, không đổi khi cuộn.
        let spot = |at: Pos2, bench: &Session<FileStore>| (locate(at, bench).line, at.x - text_left + scroll.x);
        if let Some((at, true, _, true)) = pressed
            && response.contains_pointer()
        {
            // Shift+Alt+bấm: khối từ con trỏ tới chỗ bấm. Kéo tiếp thì khối bắt đầu từ chỗ bấm.
            let cursor = bench.editor().document().cursor();
            let line = bench.editor().document().line(cursor.line);
            let from = (cursor.line, layout(cell, bench.lang(), line, None, &[]).x(cursor.col));
            let to = spot(at, bench);
            Self::select_block(bench, cell, from, to);
            self.last_click = None;
            self.block = Some((to, to));
            self.press = Some(at);
        } else if let Some((at, shift, ctrl, _)) = pressed
            && response.contains_pointer()
        {
            self.block = None;
            let now = ui.input(|i| i.time);
            let double = self
                .last_click
                .is_some_and(|(time, from)| now - time < DOUBLE_CLICK_SECS && from.distance(at) <= DRAG_DISTANCE);
            self.last_click = if double { None } else { Some((now, at)) };
            let pos = locate(at, bench);
            bench.click_text(pos, shift);
            if double {
                bench.select_word_at(pos);
            }
            ctrl_click = ctrl;
            self.press = Some(at);
        }
        let (latest, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        if let (Some(origin), Some(at)) = (self.press, latest)
            && origin.distance(at) > DRAG_DISTANCE
        {
            if let Some((from, last)) = self.block {
                let to = spot(at, bench);
                if to != last {
                    Self::select_block(bench, cell, from, to);
                    self.block = Some((from, to));
                }
            } else {
                let pos = locate(at, bench);
                bench.click_text(pos, true);
            }
        }
        if !down {
            self.press = None;
            self.block = None;
        }
        ctrl_click
    }
}

/// Các preference của vùng văn bản, do khung đưa vào qua `configure`.
#[derive(Clone, Copy)]
struct Prefs {
    indent_width: u8,
    indent_with_tabs: bool,
    line_numbers: bool,
    highlight_line: bool,
    /// Tự hiện gợi ý khi gõ. Tắt thì vẫn mở được bằng phím.
    suggest: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { indent_width: 4, indent_with_tabs: false, line_numbers: true, highlight_line: true, suggest: true }
    }
}

fn rect_of(area: Area) -> Rect {
    Rect::from_min_size(pos2(area.x, area.y), vec2(area.width, area.height))
}

fn tab_at(bench: &Session<FileStore>, index: usize) -> &Tab {
    bench.tabs().get(index).unwrap_or_else(|| bench.tabs().active())
}

/// Bề rộng khe giữa hai ô, cũng là chỗ bấm để kéo đường chia.
const GAP: f32 = 5.0;
/// Thả tab trong phần này tính từ mép thì chia ô, vào giữa hơn thì chuyển tab vào ô.
const EDGE: f32 = 0.25;
/// Ô sau khi chia không được nhỏ hơn mức này.
const SMALLEST: Vec2 = vec2(160.0, 90.0);

/// Thả ở `at` trong phần văn bản `body` của ô thì tab đi đâu, và vùng nó sẽ chiếm.
fn drop_at(pane: PaneId, body: Rect, at: Pos2) -> (TabDrop, Rect) {
    let into = (TabDrop::Into(pane), body);
    if !body.contains(at) {
        return into;
    }
    let (x, y) = ((at.x - body.left()) / body.width(), (at.y - body.top()) / body.height());
    let wide = body.width() >= SMALLEST.x * 2.0;
    let tall = body.height() >= SMALLEST.y * 2.0;
    let (left, right) = body.split_left_right_at_fraction(0.5);
    let (top, bottom) = body.split_top_bottom_at_fraction(0.5);
    [(x, Side::Left, left, wide), (1.0 - x, Side::Right, right, wide), (y, Side::Top, top, tall), (1.0 - y, Side::Bottom, bottom, tall)]
        .into_iter()
        .filter(|(distance, _, _, fits)| *fits && *distance < EDGE)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(into, |(_, side, half, _)| (TabDrop::Beside(pane, side), half))
}

/// Những gì cần giữ giữa các khung hình cho một tab.
#[derive(Default)]
struct TabView {
    text: EditorView,
    preview: super::preview::Preview,
}

pub struct FileView {
    bench: Shared,
    hub: language::Shared,
    views: HashMap<TabId, TabView>,
    prefs: Prefs,
    completing: Completing,
}

impl FileView {
    pub fn new(bench: Shared, hub: language::Shared) -> Self {
        Self { bench, hub, views: HashMap::new(), prefs: Prefs::default(), completing: Completing::default() }
    }

    #[cfg(test)]
    pub fn preview(&self) -> &super::preview::Preview {
        &self.views[&self.bench.borrow().tabs().active().id()].preview
    }

    /// Chỗ cuộn của tab đang chọn.
    #[cfg(test)]
    fn scroll(&self) -> Vec2 {
        self.views[&self.bench.borrow().tabs().active().id()].text.scroll
    }

    /// Bấm vào một ô thì ô đó được chọn, trước khi vẽ, để cú bấm rơi đúng vào văn bản của nó.
    fn focus_pressed(&self, ui: &egui::Ui, panes: &[(PaneId, Rect)]) {
        let pressed = ui.input(|i| {
            i.events.iter().any(|event| matches!(event, Event::PointerButton { button: PointerButton::Primary, pressed: true, .. }))
        });
        if pressed && let Some((pane, _)) = panes.iter().find(|(_, rect)| ui.rect_contains_pointer(*rect)) {
            self.bench.borrow_mut().focus_pane(*pane);
        }
    }

    /// Vẽ tab đang hiện của một ô vào `rect`.
    fn tab(&mut self, ui: &mut egui::Ui, pane: PaneId, rect: Rect, preedit: &str, focused: bool) {
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("pane", pane)).max_rect(rect));
        ui.shrink_clip_rect(rect);
        let mut bench = self.bench.borrow_mut();
        let Some(index) = bench.tabs().shown_in(pane) else {
            return;
        };
        let tab = tab_at(&bench, index);
        let view = self.views.entry(tab.id()).or_default();
        // Tab đang xem preview thì thay vùng soạn thảo bằng preview của file.
        if tab.view() == ViewKind::Preview {
            view.preview.show(&mut ui, tab.editor());
        } else {
            view.preview.clear(ui.ctx());
            view.text.show(&mut ui, &mut bench, index, &mut self.hub.borrow_mut(), self.prefs, preedit, focused);
        }
    }

    /// Đường chia giữa các ô, kéo để đổi tỉ lệ.
    fn dividers(&self, ui: &egui::Ui, dividers: &[Divider]) {
        for divider in dividers {
            let (gap, whole) = (rect_of(divider.gap), rect_of(divider.whole));
            let response = ui.interact(gap, ui.id().with(("divider", divider.split)), Sense::drag());
            let hot = response.hovered() || response.dragged();
            let palette = theme::palette();
            ui.painter().rect_filled(gap, 0.0, if hot { palette.selection } else { palette.current_line });
            if hot {
                ui.ctx().set_cursor_icon(match divider.axis {
                    Axis::Row => egui::CursorIcon::ResizeHorizontal,
                    Axis::Column => egui::CursorIcon::ResizeVertical,
                });
            }
            if response.dragged()
                && let Some(at) = response.interact_pointer_pos()
            {
                let ratio = match divider.axis {
                    Axis::Row => (at.x - whole.left()) / whole.width(),
                    Axis::Column => (at.y - whole.top()) / whole.height(),
                };
                self.bench.borrow_mut().resize_split(divider.split, ratio);
            }
        }
    }

    /// Đang kéo một tab: tô vùng nó sẽ chiếm, và chuyển nó khi thả chuột.
    fn drop_tab(&self, ui: &egui::Ui, bodies: &[(PaneId, Rect, Rect)]) {
        let Some(id) = egui::DragAndDrop::payload::<TabId>(ui.ctx()) else {
            return;
        };
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let Some((pane, _, body)) = bodies.iter().find(|(_, whole, _)| whole.contains(at)) else {
            return;
        };
        let (to, area) = drop_at(*pane, *body, at);
        let mut bench = self.bench.borrow_mut();
        if !bench.tabs().can_move(*id, to) {
            return;
        }
        ui.painter().rect_filled(area, 0.0, theme::palette().keyword.gamma_multiply(0.2));
        if ui.input(|i| i.pointer.primary_released()) {
            bench.move_tab(*id, to);
        }
    }

    /// Phím của danh sách gợi ý đang hiện. `false` thì phím thuộc về văn bản.
    fn completion_key(&mut self, input: &domain::Input) -> bool {
        let mut bench = self.bench.borrow_mut();
        self.completing.check(&bench);
        if !self.completing.is_visible() {
            return false;
        }
        let step = match input {
            domain::Input::Move { motion: domain::Motion::Up, extend: false } => -1,
            domain::Input::Move { motion: domain::Motion::Down, extend: false } => 1,
            domain::Input::Move { motion: domain::Motion::PageUp, extend: false } => -9,
            domain::Input::Move { motion: domain::Motion::PageDown, extend: false } => 9,
            domain::Input::Enter | domain::Input::Tab => {
                let enter = matches!(input, domain::Input::Enter);
                return self.completing.accept(&mut bench, &mut self.hub.borrow_mut().languages, enter);
            }
            domain::Input::Escape => {
                self.completing.close();
                return true;
            }
            _ => return false,
        };
        self.completing.step(step);
        true
    }

    /// Nhận trả lời của server rồi vẽ danh sách cạnh con trỏ.
    fn completion_view(&mut self, ctx: &egui::Context, focused: bool, can_click: bool) {
        let mut bench = self.bench.borrow_mut();
        let mut hub = self.hub.borrow_mut();
        if !focused {
            self.completing.close();
        }
        if self.completing.receive(&mut bench, &mut hub.languages) {
            bench.report(t("language.no_suggestion"));
        }
        let Some(cursor) = hub.cursor.filter(|_| self.completing.is_visible()) else {
            return;
        };
        let note = self.completing.is_alone().then(|| {
            let family = bench.editor().path().and_then(|path| hub.languages.family_of(path));
            family.map(|family| tf("language.basic", &[&language::status_text(&hub, bench.root(), family)]))
        });
        let note = note.flatten();
        // Bấm ra ngoài danh sách thì đóng, kể cả khi con trỏ không đổi chỗ.
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        if pressed.is_some_and(|at| !super::completion::covers(ctx, at)) {
            return self.completing.close();
        }
        if let Some(index) = super::completion::show(ctx, &self.completing, cursor, note.as_deref())
            && can_click
        {
            self.completing.select(index);
            self.completing.accept(&mut bench, &mut hub.languages, false);
        }
    }

    fn package_input(&self, input: &domain::Input) -> Input {
        let page = self.views.get(&self.bench.borrow().tabs().active().id()).map_or(1, |view| view.text.page());
        match input.clone() {
            domain::Input::Text(text) => Input::Text(text),
            domain::Input::Paste(text) => Input::Paste(text),
            domain::Input::Enter => Input::Enter,
            domain::Input::Tab => Input::Tab,
            domain::Input::Backspace => Input::Backspace,
            domain::Input::Delete => Input::Delete,
            domain::Input::Escape => Input::Escape,
            domain::Input::Move { motion, extend } => {
                let motion = match motion {
                    domain::Motion::Left => Motion::Left,
                    domain::Motion::Right => Motion::Right,
                    domain::Motion::WordLeft => Motion::WordLeft,
                    domain::Motion::WordRight => Motion::WordRight,
                    domain::Motion::Up => Motion::Up,
                    domain::Motion::Down => Motion::Down,
                    domain::Motion::Home => Motion::Home,
                    domain::Motion::End => Motion::End,
                    domain::Motion::PageUp => Motion::PageUp(page),
                    domain::Motion::PageDown => Motion::PageDown(page),
                };
                Input::Move { motion, extend }
            }
        }
    }
}

impl Module for FileView {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn configure(&mut self, values: &Values) {
        let flag = |key: &str, old: bool| match values.get(key) {
            Some(Value::Flag(flag)) => *flag,
            _ => old,
        };
        if let Some(Value::Number(width)) = values.get("indent_width") {
            self.prefs.indent_width = u8::try_from(*width).unwrap_or(self.prefs.indent_width);
        }
        self.prefs.indent_with_tabs = flag("indent_with_tabs", self.prefs.indent_with_tabs);
        self.prefs.line_numbers = flag("line_numbers", self.prefs.line_numbers);
        self.prefs.suggest = flag("suggest", self.prefs.suggest);
        self.prefs.highlight_line = flag("highlight_line", self.prefs.highlight_line);
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn ShellFrame) -> Vec<Request> {
        let preedit = frame.preedit().to_string();
        let focused = frame.focused();
        let can_click = frame.can_click();
        egui::CentralPanel::default().frame(Frame::new().fill(theme::palette().background)).show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            ui.allocate_rect(area, Sense::hover());
            let whole = Area { x: area.left(), y: area.top(), width: area.width(), height: area.height() };
            let (panes, dividers) = self.bench.borrow().tabs().layout().place(whole, GAP);
            let panes: Vec<(PaneId, Rect)> = panes.into_iter().map(|(pane, area)| (pane, rect_of(area))).collect();
            if can_click {
                self.focus_pressed(ui, &panes);
            }
            let mut action = None;
            let mut bodies = Vec::with_capacity(panes.len());
            for &(pane, rect) in &panes {
                let mut body = rect;
                // Một ô thì dải tab do module `tab_bar` vẽ ở trên.
                if panes.len() > 1 {
                    let mut top = ui.new_child(egui::UiBuilder::new().id_salt(("strip", pane)).max_rect(rect));
                    top.shrink_clip_rect(rect);
                    let (strip, wanted) = tab_bar::strip(&mut top, &self.bench.borrow(), pane, can_click);
                    action = action.or(wanted);
                    body.min.y = strip.bottom().min(rect.bottom());
                }
                self.tab(ui, pane, body, &preedit, focused);
                bodies.push((pane, rect, body));
            }
            self.dividers(ui, &dividers);
            self.drop_tab(ui, &bodies);
            let mut bench = self.bench.borrow_mut();
            if let Some(action) = action {
                action.run(&mut bench);
            }
            // Tab đã đóng hoặc đang khuất không giữ ảnh và bản phân tích.
            self.views.retain(|id, view| {
                let index = bench.tabs().position(*id);
                let hidden = index.and_then(|index| bench.tabs().get(index)).is_none_or(|tab| bench.tabs().shown_in(tab.pane()) != index);
                if hidden {
                    view.preview.clear(ui.ctx());
                }
                index.is_some()
            });
        });
        self.completion_view(ui.ctx(), focused && preedit.is_empty(), can_click);
        follow_up(&self.bench)
    }

    fn handle(&mut self, input: &domain::Input) -> Vec<Request> {
        if !self.completion_key(input) {
            let edit = self.package_input(input);
            let mut bench = self.bench.borrow_mut();
            let before = bench.editor().document().revision();
            bench.edit(edit, self.prefs.indent_width, self.prefs.indent_with_tabs);
            let changed = bench.editor().document().revision() != before;
            let mut hub = self.hub.borrow_mut();
            match input {
                domain::Input::Text(text) if changed && (self.prefs.suggest || self.completing.is_open()) => {
                    self.completing.typed(&bench, &mut hub.languages, text);
                }
                domain::Input::Backspace if changed => self.completing.erased(&bench, &mut hub.languages),
                _ => self.completing.close(),
            }
        }
        follow_up(&self.bench)
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        self.completing.close();
        let mut bench = self.bench.borrow_mut();
        let copied = match name {
            "completion.open" => {
                bench.other_key();
                if !self.completing.ask(&bench, &mut self.hub.borrow_mut().languages, None, true) {
                    bench.report(t("language.no_server"));
                }
                None
            }
            "file.save" => {
                bench.save();
                None
            }
            "edit.undo" => {
                bench.undo();
                None
            }
            "edit.redo" => {
                bench.redo();
                None
            }
            "file.untitled" => {
                bench.new_untitled();
                None
            }
            "edit.toggleComment" => {
                bench.toggle_comment();
                None
            }
            "navigate.back" => {
                bench.go_back();
                None
            }
            "navigate.forward" => {
                bench.go_forward();
                None
            }
            "language.definition" => {
                EditorView::ask_definition(&mut bench, &mut self.hub.borrow_mut());
                None
            }
            "edit.addCaretAbove" => {
                bench.text_mut().add_caret(false);
                None
            }
            "edit.addCaretBelow" => {
                bench.text_mut().add_caret(true);
                None
            }
            "edit.duplicate" => {
                bench.duplicate();
                None
            }
            "edit.selectNextSame" => {
                bench.select_next_same();
                None
            }
            "view.preview" => {
                if !bench.toggle_preview() {
                    let reason = if bench.editor().is_picture() { "notice.picture_only" } else { "notice.no_preview" };
                    bench.report(t(reason));
                }
                None
            }
            "edit.copy" => bench.copy(),
            "edit.cut" => bench.cut(),
            "edit.selectAll" => {
                bench.select_all();
                None
            }
            _ => return None,
        };
        drop(bench);
        let mut requests: Vec<Request> = copied.into_iter().map(Request::Copy).collect();
        requests.extend(follow_up(&self.bench));
        Some(requests)
    }

    fn window_title(&self) -> Option<String> {
        let bench = self.bench.borrow();
        let modified = if bench.editor().document().is_modified() { "● " } else { "" };
        let name = bench.file_name().unwrap_or_else(|| notice::untitled().into());
        Some(format!("{modified}{name} - {}", crate::brand::NAME))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::App;
    use std::path::Path;
    use std::time::Instant;

    /// Cửa sổ giả 1000x700 để chạy từng khung hình.
    struct Window {
        ctx: egui::Context,
        bench: Session<FileStore>,
        view: EditorView,
    }

    impl Window {
        fn open(name: &str, text: &str) -> Self {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-view");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            let ctx = egui::Context::default();
            theme::install(&ctx, "", 15);
            let bench = Session::file(FileStore, dir.clone(), Path::new(&path));
            let mut window = Self { ctx, bench, view: EditorView::default() };
            window.frame(vec![]);
            window.frame(vec![]);
            window
        }

        fn frame(&mut self, events: Vec<Event>) {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)));
            let input = egui::RawInput { screen_rect, events, ..Default::default() };
            let output = self.ctx.run_ui(input, |ui| self.view.show(ui, &mut self.bench, 0, &mut Hub::default(), Prefs::default(), "", true));
            self.ctx.tessellate(output.shapes, output.pixels_per_point);
        }

        fn selected(&self) -> Option<String> {
            self.bench.editor().document().selected_text()
        }
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    #[test]
    fn shift_alt_up_adds_a_cursor_that_types_with_the_first() {
        let mut app = App::file("add-caret", "a.md");
        app.input(domain::Input::Enter);
        app.press("shift+alt+arrowup");
        app.input(domain::Input::Text("x".into()));
        assert_eq!(app.text(), "x\nxalpha\n");
    }

    #[test]
    fn ctrl_d_duplicates_and_alt_j_selects_the_next_same_word() {
        let mut app = App::file("duplicate", "a.md");
        app.press("ctrl+d");
        assert_eq!(app.text(), "alpha\nalpha\n");
        for _ in 0..2 {
            app.press("alt+j");
        }
        app.input(domain::Input::Text("x".into()));
        assert_eq!(app.text(), "x\nx\n");
        app.press("ctrl+z");
        assert_eq!(app.text(), "alpha\nalpha\n");
        app.press("ctrl+shift+v");
        app.press("ctrl+d");
        assert_eq!(app.text(), "alpha\nalpha\n", "đang xem trước thì không sửa");
    }

    #[test]
    fn preview_shows_the_file_and_refuses_edits_until_the_text_is_back() {
        let mut app = App::file("preview-toggle", "a.md");
        app.press("ctrl+shift+v");
        assert_eq!(app.gui.bench.borrow().view(), ViewKind::Preview);
        app.draw(Vec::new());
        assert!(crate::testing::text_at(&app.draw(Vec::new()), "alpha").is_some(), "nội dung hiện ở chế độ xem trước");
        app.input(domain::Input::Text("x".into()));
        assert_eq!(app.text(), "alpha\n", "xem trước không sửa được");
        assert!(app.message().contains(t("notice.previewing")), "{}", app.message());
        app.press("ctrl+shift+v");
        assert_eq!(app.gui.bench.borrow().view(), ViewKind::Text);
        app.input(domain::Input::Text("x".into()));
        assert_eq!(app.text(), "xalpha\n");
    }

    #[test]
    fn a_rust_file_has_no_preview_and_says_so() {
        let mut app = App::file("preview-none", "main.rs");
        app.press("ctrl+shift+v");
        assert_eq!(app.gui.bench.borrow().view(), ViewKind::Text);
        assert!(app.message().contains(t("notice.no_preview")), "{}", app.message());
    }

    #[test]
    fn a_double_click_selects_the_word_under_the_pointer() {
        let mut app = App::file("double-click", "a.md");
        app.draw(Vec::new());
        let word = crate::testing::text_at(&app.draw(Vec::new()), "alpha").unwrap();
        app.click(word + vec2(3.0, 3.0));
        app.click(word + vec2(3.0, 3.0));
        assert_eq!(app.gui.bench.borrow().editor().document().selected_text().as_deref(), Some("alpha"));
    }

    #[test]
    fn dragging_with_shift_and_alt_selects_a_block_with_a_cursor_on_each_line() {
        let mut app = App::file("block", "a.md");
        app.input(domain::Input::Paste("one 1\nx\ntwo 2\nsix 6\n".into()));
        app.draw(Vec::new());
        let shown = app.draw(Vec::new());
        let (from, to) = (crate::testing::text_at(&shown, "one 1").unwrap(), crate::testing::text_at(&shown, "six 6").unwrap());
        let digit = app.ctx.fonts_mut(|f| f.glyph_width(&theme::font(), '0'));
        let held = egui::Modifiers { alt: true, shift: true, ..Default::default() };
        // Kéo xuống: ba dòng đủ dài, dòng `x` quá ngắn nên bị bỏ.
        app.drag_with(from + vec2(digit * 2.0, 5.0), to + vec2(digit * 4.0, 5.0), held);
        assert_eq!(app.gui.bench.borrow().editor().document().selected_text().as_deref(), Some("e \no \nx "));
        app.input(domain::Input::Text("_".into()));
        assert_eq!(app.text(), "on_1\nx\ntw_2\nsi_6\nalpha\n");
        app.press("ctrl+z");
        assert_eq!(app.text(), "one 1\nx\ntwo 2\nsix 6\nalpha\n");
        // Kéo thẳng lên: chỉ có con trỏ, không bôi gì. Con trỏ chính ở dòng thả chuột.
        app.drag_with(to + vec2(0.0, 5.0), from + vec2(0.0, 5.0), held);
        let bench = app.gui.bench.borrow();
        let document = bench.editor().document();
        assert_eq!((document.cursor(), document.extra_carets().len()), (Pos { line: 0, col: 0 }, 3));
        assert_eq!(document.selected_text(), None);
    }

    #[test]
    fn a_shift_alt_click_makes_a_block_from_the_cursor_and_a_plain_click_ends_it() {
        let mut app = App::file("block-click", "a.md");
        app.input(domain::Input::Paste("one\ntwo\n".into()));
        app.press("ctrl+z");
        app.press("ctrl+y");
        app.draw(Vec::new());
        let at = crate::testing::text_at(&app.draw(Vec::new()), "one").unwrap() + vec2(0.0, 5.0);
        let held = egui::Modifiers { alt: true, shift: true, ..Default::default() };
        app.drag_with(at, at, held);
        assert_eq!(app.gui.bench.borrow().editor().document().extra_carets().len(), 2);
        app.click(at);
        assert!(app.gui.bench.borrow().editor().document().extra_carets().is_empty());
    }

    #[test]
    fn cut_and_copy_without_a_selection_take_the_whole_line() {
        let mut app = App::file("line-cut", "a.md");
        app.input(domain::Input::Text("x".into()));
        assert_eq!(app.command("edit.cut"), vec![Request::Copy("xalpha\n".into())]);
        assert_eq!(app.text(), "\n", "file vẫn kết thúc bằng xuống dòng");
        app.input(domain::Input::Text("ab".into()));
        app.input(domain::Input::Paste("xalpha\n".into()));
        assert_eq!(app.text(), "xalpha\nab\n", "dán thành dòng riêng ở trên");
        assert_eq!(app.command("edit.copy"), vec![Request::Copy("ab\n".into())]);
        assert_eq!(app.text(), "xalpha\nab\n");
    }

    #[test]
    fn fast_mouse_actions_inside_one_frame_are_kept() {
        let mut window = Window::open("mouse.txt", "một hai\nba bốn\n");
        let (from, to) = (pos2(46.0, 30.0), pos2(300.0, 30.0));
        window.frame(vec![Event::PointerMoved(from), button(from, true), button(from, false)]);
        assert_eq!(window.bench.editor().document().cursor(), Pos { line: 1, col: 0 });
        window.frame(vec![Event::PointerMoved(from), button(from, true), Event::PointerMoved(to)]);
        window.frame(vec![button(to, false)]);
        assert_eq!(window.selected().as_deref(), Some("ba bốn"));
    }

    /// Đo thời gian xử lý và vẽ một phím. Chạy: cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore = "đo hiệu năng, chỉ có nghĩa với bản release"]
    fn key_latency() {
        let many: String = (0..50_000).map(|i| format!("fn item_{i}() {{ let x = \"dòng {i}\"; }} // ghi chú\n")).collect();
        for (name, text) in [("big.rs", many), ("long.js", "let a = \"việt\"; ".repeat(62_500))] {
            let mut window = Window::open(name, &text);
            let mut times: Vec<f64> = (0..200)
                .map(|step| {
                    let start = Instant::now();
                    if step % 4 == 3 {
                        window.bench.edit(Input::Move { motion: Motion::PageDown(20), extend: false }, 4, false);
                    } else {
                        window.bench.edit(Input::Text("u".into()), 4, false);
                    }
                    window.frame(vec![]);
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!("{name}: trung bình {:.2} ms, tệ nhất {:.2} ms", times.iter().sum::<f64>() / 200.0, times[199]);
        }
    }

    /// Một file 300 dòng trong thư mục test, mở thành tab.
    fn open_long(app: &mut App, name: &str) {
        let text: String = (0..300).map(|i| format!("dòng {i}\n")).collect();
        std::fs::write(app.dir.join(name), text).unwrap();
        app.open(name);
        app.draw(Vec::new());
    }

    fn go_to(app: &mut App, line: usize) {
        app.gui.bench.borrow_mut().text_mut().goto(Pos { line, col: 0 });
        app.draw(Vec::new());
    }

    #[test]
    fn each_tab_keeps_its_own_scroll() {
        let mut app = App::folder("scroll");
        app.command("view.explorer");
        open_long(&mut app, "one.txt");
        go_to(&mut app, 200);
        go_to(&mut app, 190);
        let kept = app.module::<FileView>(NAME).scroll();
        assert!(kept.y > 0.0);
        open_long(&mut app, "two.txt");
        assert_eq!(app.module::<FileView>(NAME).scroll(), Vec2::ZERO);
        app.command("tab.prev");
        app.draw(Vec::new());
        assert_eq!(app.module::<FileView>(NAME).scroll(), kept, "con trỏ giữa màn hình vẫn ở giữa");
    }

    #[test]
    fn every_command_runs_on_a_fresh_window() {
        for command in crate::keymap::COMMANDS {
            let mut app = App::file("every", "a.md");
            app.draw(Vec::new());
            app.command(command.name);
            app.scan();
            app.draw(Vec::new());
            app.input(domain::Input::Escape);
            app.draw(Vec::new());
        }
    }

    #[test]
    fn conflict_needs_a_second_save() {
        let mut app = App::file("conflict", "a.md");
        let file = app.dir.join("a.md");
        app.input(domain::Input::Text("X".into()));
        std::fs::write(&file, "outside\n").unwrap();
        app.command("file.save");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(editor::Notice::Conflict)));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "outside\n");
        app.command("file.save");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Xalpha\n");
    }

    #[test]
    fn makefile_indents_with_tab() {
        let mut app = App::file("makefile", "Makefile");
        app.input(domain::Input::Tab);
        assert_eq!(app.text(), "\t");
    }

    #[test]
    fn indent_follows_preferences_except_makefile() {
        let mut app = App::file("indent", "a.md");
        app.set("preferences.indent_width", "2");
        app.input(domain::Input::Tab);
        assert_eq!(app.text(), "  alpha\n");
        app.set("preferences.indent_with_tabs", "true");
        app.input(domain::Input::Tab);
        assert_eq!(app.text(), "  \talpha\n");

        let mut make = App::file("indent-make", "Makefile");
        make.set("preferences.indent_with_tabs", "false");
        make.input(domain::Input::Tab);
        assert_eq!(make.text(), "\t", "Makefile chưa có trên đĩa nên buffer rỗng");
    }

    #[test]
    fn f12_without_a_running_server_says_so_and_back_with_no_history_does_nothing() {
        let mut app = App::file("definition-f12", "a.md");
        let before = app.text();
        app.press("alt+arrowleft");
        assert_eq!(app.text(), before, "quay lại khi chưa nhảy đâu thì không đổi gì");
        assert_eq!(app.path().as_deref(), Some(app.dir.join("a.md").as_path()));
        app.press("f12");
        assert_eq!(app.message(), crate::i18n::t("language.no_server"));
    }

    /// Tên file của từng ô, từ trái sang phải và từ trên xuống dưới.
    fn panes(app: &App) -> Vec<Vec<String>> {
        let bench = app.gui.bench.borrow();
        let tabs = bench.tabs();
        let name = |tab: &Tab| tab.editor().path().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        tabs.layout().panes().into_iter().map(|pane| tabs.in_pane(pane).map(|(_, tab)| name(tab)).collect()).collect()
    }

    /// Chỗ bấm được của một đoạn chữ. Chữ có ở nhiều nơi thì lấy chỗ đầu tiên thỏa `keep`.
    fn find(app: &mut App, text: &str, keep: impl Fn(Pos2) -> bool) -> Pos2 {
        app.draw(Vec::new());
        let output = app.draw(Vec::new());
        let found = output.shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.text() == text && keep(shape.pos) => Some(shape.pos),
            _ => None,
        });
        found.unwrap_or_else(|| panic!("không thấy {text}")) + vec2(4.0, 4.0)
    }

    /// Cửa sổ 900x600 không có sidebar, có `a.md` và `b.md`.
    fn two_files(tag: &str) -> App {
        let mut app = App::file(tag, "a.md");
        app.open("b.md");
        app
    }

    /// Kéo tab tới một điểm. Tên tab nằm ở nửa trên, còn breadcrumb cùng tên nằm ở đáy.
    fn drag_tab(app: &mut App, name: &str, to: Pos2) {
        let from = find(app, name, |at| at.y < 400.0);
        app.drag(from, to);
    }

    #[test]
    fn dropping_a_tab_on_each_edge_splits_that_way_and_both_files_show() {
        for (to, order, side_by_side) in [
            (pos2(20.0, 300.0), ["b.md", "a.md"], true),
            (pos2(880.0, 300.0), ["a.md", "b.md"], true),
            (pos2(450.0, 50.0), ["b.md", "a.md"], false),
            (pos2(450.0, 540.0), ["a.md", "b.md"], false),
        ] {
            let mut app = two_files("split-edge");
            drag_tab(&mut app, "b.md", to);
            assert_eq!(panes(&app), [[order[0]], [order[1]]], "{to:?}");
            let (alpha, beta) = (find(&mut app, "alpha", |_| true), find(&mut app, "beta", |_| true));
            assert_eq!((alpha.x - beta.x).abs() > 300.0, side_by_side, "{to:?}: {alpha:?} {beta:?}");
            app.input(domain::Input::Text("x".into()));
            assert_eq!(app.text(), "xbeta\n", "tab vừa chuyển nhận phím");
        }
    }

    #[test]
    fn four_files_make_four_quarters_and_typing_goes_to_the_clicked_one() {
        let mut app = two_files("split-four");
        for name in ["c.md", "d.md"] {
            std::fs::write(app.dir.join(name), format!("{name} text\n")).unwrap();
            app.open(name);
        }
        drag_tab(&mut app, "b.md", pos2(880.0, 300.0));
        drag_tab(&mut app, "c.md", pos2(200.0, 540.0));
        drag_tab(&mut app, "d.md", pos2(700.0, 540.0));
        assert_eq!(panes(&app), [["a.md"], ["c.md"], ["b.md"], ["d.md"]]);
        for (text, typed) in [("alpha", "1alpha\n"), ("d.md text", "2d.md text\n"), ("beta", "3beta\n"), ("c.md text", "4c.md text\n")] {
            let at = find(&mut app, text, |_| true) - vec2(4.0, 0.0);
            app.click(at);
            app.input(domain::Input::Text(typed[..1].into()));
            assert_eq!(app.text(), typed);
        }
        app.command("file.save");
        assert_eq!(std::fs::read_to_string(app.dir.join("c.md")).unwrap(), "4c.md text\n");
        assert_eq!(std::fs::read_to_string(app.dir.join("a.md")).unwrap(), "alpha\n", "chỉ lưu ô đang chọn");
    }

    #[test]
    fn dropping_in_the_middle_joins_the_pane_and_an_empty_pane_goes_away() {
        let mut app = two_files("split-join");
        drag_tab(&mut app, "b.md", pos2(880.0, 300.0));
        assert_eq!(panes(&app).len(), 2);
        drag_tab(&mut app, "b.md", pos2(220.0, 300.0));
        assert_eq!(panes(&app), [["a.md", "b.md"]]);
        drag_tab(&mut app, "b.md", pos2(880.0, 300.0));
        app.command("tab.close");
        assert_eq!(panes(&app), [["a.md"]]);
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
    }

    #[test]
    fn a_tab_dropped_where_nothing_changes_stays_and_a_click_still_selects() {
        let mut app = two_files("split-none");
        drag_tab(&mut app, "b.md", pos2(450.0, 300.0));
        assert_eq!(panes(&app), [["a.md", "b.md"]]);
        let tab = find(&mut app, "a.md", |at| at.y < 400.0);
        app.click(tab);
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
        app.command("tab.close");
        drag_tab(&mut app, "b.md", pos2(880.0, 300.0));
        assert_eq!(panes(&app), [["b.md"]], "ô chỉ có một tab thì không chia");
    }

    #[test]
    fn dragging_the_divider_changes_the_widths() {
        let mut app = two_files("split-ratio");
        drag_tab(&mut app, "b.md", pos2(880.0, 300.0));
        let before = find(&mut app, "beta", |_| true).x;
        app.drag(pos2(450.0, 300.0), pos2(250.0, 300.0));
        let after = find(&mut app, "beta", |_| true).x;
        assert!((before - after - 200.0).abs() < 6.0, "{before} -> {after}");
        assert_eq!(app.path(), Some(app.dir.join("b.md")), "kéo đường chia không đổi ô đang chọn");
    }

    #[test]
    fn a_pane_keeps_its_scroll_when_another_one_is_used_or_the_tab_moves() {
        let mut app = App::file("split-scroll", "a.md");
        open_long(&mut app, "long.txt");
        drag_tab(&mut app, "long.txt", pos2(880.0, 300.0));
        go_to(&mut app, 200);
        let kept = app.module::<FileView>(NAME).scroll();
        assert!(kept.y > 0.0);
        let alpha = find(&mut app, "alpha", |_| true);
        app.click(alpha);
        app.input(domain::Input::Text("x".into()));
        app.command("tab.next");
        app.gui.bench.borrow_mut().open_path(app.dir.join("long.txt"));
        app.draw(Vec::new());
        assert_eq!(app.module::<FileView>(NAME).scroll(), kept);
        drag_tab(&mut app, "long.txt", pos2(220.0, 300.0));
        assert_eq!(panes(&app).len(), 1);
        assert!(app.module::<FileView>(NAME).scroll().y > 0.0, "chuyển ô không cuộn về đầu");
    }

    #[test]
    fn quitting_asks_about_unsaved_text_in_a_pane_that_is_not_selected() {
        let mut app = two_files("split-quit");
        drag_tab(&mut app, "b.md", pos2(880.0, 300.0));
        app.input(domain::Input::Text("x".into()));
        let alpha = find(&mut app, "alpha", |_| true);
        app.click(alpha);
        app.gui.bench.borrow_mut().request_quit();
        assert!(!app.gui.bench.borrow().should_quit());
        assert_eq!(app.path(), Some(app.dir.join("b.md")), "chọn đúng ô còn thay đổi");
    }

    #[test]
    fn a_small_pane_takes_the_tab_instead_of_splitting() {
        let (pane, big) = (editor::Tabs::new(editor::Editor::untitled()).active_pane(), Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)));
        assert_eq!(drop_at(pane, big, pos2(5.0, 150.0)).0, TabDrop::Beside(pane, Side::Left));
        assert_eq!(drop_at(pane, big, pos2(200.0, 150.0)).0, TabDrop::Into(pane));
        let narrow = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 300.0));
        assert_eq!(drop_at(pane, narrow, pos2(5.0, 150.0)).0, TabDrop::Into(pane));
        assert_eq!(drop_at(pane, narrow, pos2(5.0, 290.0)).0, TabDrop::Beside(pane, Side::Bottom));
    }
}
