//! Ô nhập tự vẽ, kết quả gom theo file, chỉ vẽ dòng đang thấy. Ô phải gọi `set_ime` thì bộ gõ mới được bật.

use crate::i18n::{t, tf};
use std::path::{Path, PathBuf};

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align2, Rect, Sense, Stroke, pos2, vec2};
use editor::{ProjectMatch, QueryBox};

use crate::shared::{self, Shared};
use crate::window::view::set_ime;
use crate::theme;
use crate::window::domain::{Input, Motion, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "folder_search";
const ROW: f32 = 22.0;
const BOX: f32 = 28.0;
const TOGGLE: f32 = 28.0;
const TOGGLES: usize = 3;

pub struct FolderSearch {
    bench: Shared,
    query: QueryBox,
    /// Thư mục của chữ và kết quả đang giữ.
    root: PathBuf,
    scroll: f32,
}

enum Item<'a> {
    File(&'a Path),
    Hit(usize, &'a ProjectMatch),
}

impl FolderSearch {
    pub fn new(bench: Shared) -> Self {
        let root = bench.borrow().root().to_path_buf();
        Self { bench, query: QueryBox::default(), root, scroll: 0.0 }
    }

    /// Đổi thư mục thì bỏ chữ và kết quả cũ.
    fn sync_root(&mut self) {
        let root = self.bench.borrow().root().to_path_buf();
        if root != self.root {
            self.root = root;
            self.query.clear();
        }
    }

    fn open(&mut self, found: ProjectMatch) -> Vec<Request> {
        self.bench.borrow_mut().open_match(found);
        shared::follow_up(&self.bench)
    }
}

impl Module for FolderSearch {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn activated(&mut self) {
    }

    /// Quét một bước. Khung gọi lại tới khi hết giờ của khung hình.
    fn tick(&mut self) -> bool {
        self.sync_root();
        let bench = self.bench.borrow();
        self.query.search_mut().is_some_and(|search| !search.step(bench.store(), 1))
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        self.sync_root();
        let requests = match name {
            "view.search" => {
                let selected = self.bench.borrow().editor().document().selected_text();
                if let Some(text) = selected.filter(|text| !text.contains('\n')) {
                    self.query.prefill(text);
                }
                vec![Request::Show(NAME.into())]
            }
            // Ô tìm có clipboard riêng: các lệnh này làm việc trên chữ trong ô, không phải văn bản.
            "edit.selectAll" => {
                self.query.select_all();
                Vec::new()
            }
            "edit.copy" => self.query.copy().map(Request::Copy).into_iter().collect(),
            "edit.cut" => self.query.cut().map(Request::Copy).into_iter().collect(),
            "edit.undo" | "edit.redo" => Vec::new(),
            _ => return None,
        };
        self.bench.borrow_mut().other_key();
        Some(requests)
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        self.bench.borrow_mut().other_key();
        self.sync_root();
        // Mọi thao tác đều bỏ chọn tất cả. Gõ, dán, Backspace thì thay chữ đang chọn trước.
        let all = self.query.take_all();
        match input {
            Input::Text(text) | Input::Paste(text) => self.query.insert(text, all),
            Input::Backspace => self.query.backspace(all),
            Input::Escape => return vec![Request::Focus(crate::file_view::NAME.into())],
            Input::Move { motion: Motion::Up, .. } => self.query.up(),
            Input::Move { motion: Motion::Down, .. } => self.query.down(),
            Input::Enter => {
                if let Some(found) = self.query.enter(self.root.clone()) {
                    return self.open(found);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        let rect = ui.available_rect_before_wrap();
        let focused = frame.focused();
        let input = Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(rect.width() - 16.0, BOX));
        let can_click = frame.can_click();
        let mut requests = input_box(ui, input, &mut self.query, frame.preedit(), focused, can_click);

        let status = Rect::from_min_size(pos2(rect.left(), input.bottom() + 4.0), vec2(rect.width(), ROW));
        ui.painter_at(status).text(
            pos2(status.left() + 10.0, status.center().y),
            Align2::LEFT_CENTER,
            status_text(&self.query),
            theme::font(),
            theme::palette().comment,
        );

        let body = Rect::from_min_max(pos2(rect.left(), status.bottom()), rect.max);
        let response = ui.allocate_rect(body, Sense::CLICK);
        let painter = ui.painter_at(body);
        let items = items(&self.query);
        let count = items.len();
        if response.contains_pointer() {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.scroll = self.scroll.clamp(0.0, (count as f32 * ROW - body.height()).max(0.0));

        let selected = self.query.selected();
        let first = (self.scroll / ROW) as usize;
        let last = (first + (body.height() / ROW) as usize + 2).min(count);
        for (at, item) in items.iter().enumerate().take(last).skip(first) {
            let y = body.top() + at as f32 * ROW - self.scroll;
            let band = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), ROW));
            match item {
                Item::File(path) => {
                    let name = path.strip_prefix(&self.root).unwrap_or(path).display().to_string();
                    painter.text(
                        pos2(band.left() + 10.0, band.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        theme::bold_font(),
                        theme::palette().ink,
                    );
                }
                Item::Hit(index, found) => {
                    if *index == selected && focused {
                        painter.rect_filled(band, 0.0, theme::palette().selected_row);
                    }
                    let text = format!("{:>5}  {}", found.line + 1, found.preview);
                    painter.text(
                        pos2(band.left() + 18.0, band.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        theme::font(),
                        theme::palette().ink,
                    );
                }
            }
        }

        let clicked = response
            .clicked()
            .then_some(())
            .filter(|()| can_click)
            .and_then(|()| response.interact_pointer_pos())
            .and_then(|at| match items.get(((at.y - body.top() + self.scroll) / ROW) as usize) {
                Some(Item::Hit(_, found)) => Some((*found).clone()),
                _ => None,
            });
        if let Some(found) = clicked {
            requests.extend(self.open(found));
        }
        requests
    }
}

/// Dòng file và các kết quả thuộc file đó, theo thứ tự đã quét.
fn items(query: &QueryBox) -> Vec<Item<'_>> {
    let Some(search) = query.search() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut current: Option<&Path> = None;
    for (index, found) in search.results().iter().enumerate() {
        if current != Some(found.path.as_path()) {
            current = Some(found.path.as_path());
            out.push(Item::File(&found.path));
        }
        out.push(Item::Hit(index, found));
    }
    out
}

fn status_text(query: &QueryBox) -> String {
    match query.search() {
        None if query.query().is_empty() => t("folder_search.hint_start").into(),
        None => t("folder_search.hint_enter").into(),
        Some(search) if search.error().is_some() => tf("folder_search.bad_regex", &[search.error().unwrap_or_default()]),
        Some(search) if !search.is_done() => tf("folder_search.searching", &[&search.results().len().to_string()]),
        Some(search) if search.truncated() => {
            tf("folder_search.truncated", &[&search.results().len().to_string(), &editor::MAX_RESULTS.to_string()])
        }
        Some(search) if search.results().is_empty() => t("folder_search.none").into(),
        Some(search) => tf("folder_search.count", &[&search.results().len().to_string()]),
    }
}

/// Ô nhập và ba công tắc bên phải: `Aa` (đúng hoa thường), `ab` (nguyên từ), `.*` (regex).
/// Chữ đang soạn được gạch chân sau chữ đã gõ. Chữ dài thì cuộn để thấy con trỏ.
fn input_box(ui: &mut egui::Ui, rect: Rect, state: &mut QueryBox, preedit: &str, focused: bool, can_click: bool) -> Vec<Request> {
    let split = rect.right() - TOGGLE * TOGGLES as f32;
    let field = Rect::from_min_max(rect.min, pos2(split, rect.bottom()));
    let mut requests = Vec::new();
    if ui.interact(field, ui.id().with("search-field"), Sense::CLICK).clicked() && can_click {
        requests.push(Request::Show(NAME.into()));
    }
    let cells: [Rect; TOGGLES] = std::array::from_fn(|index| {
        let left = split + TOGGLE * index as f32;
        Rect::from_min_max(pos2(left, rect.top()), pos2(left + TOGGLE, rect.bottom()))
    });
    let toggles = [
        ("search-case", "Aa", state.case_sensitive(), t("folder_search.toggle_case")),
        ("search-word", "ab", state.whole_word(), t("folder_search.toggle_word")),
        ("search-regex", ".*", state.regex(), t("folder_search.toggle_regex")),
    ];
    let border = if focused { theme::palette().ink } else { theme::palette().comment };
    let painter = ui.painter_at(rect);
    painter.rect(rect, 3.0, theme::palette().background, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    for (index, (id, label, on, hint)) in toggles.into_iter().enumerate() {
        let cell = cells[index];
        let response = ui.interact(cell, ui.id().with(id), Sense::CLICK).on_hover_text(hint);
        if response.clicked() && can_click {
            match index {
                0 => state.toggle_case(),
                1 => state.toggle_whole_word(),
                _ => state.toggle_regex(),
            }
        }
        if on {
            painter.rect_filled(cell.shrink(4.0), 2.0, theme::palette().selected_row);
        }
        let color = if on { theme::palette().ink } else { theme::palette().comment };
        if index == 1 {
            // Icon nguyên từ: chữ "ab" nằm trên một gạch chữ U, như icon khớp nguyên từ thường gặp.
            let center = cell.center();
            painter.text(pos2(center.x, center.y - 3.0), Align2::CENTER_CENTER, label, theme::bold_font(), color);
            let (left, right, bottom) = (cell.left() + 6.0, cell.right() - 6.0, cell.bottom() - 6.0);
            let stroke = Stroke::new(1.5, color);
            painter.line_segment([pos2(left, bottom), pos2(right, bottom)], stroke);
            painter.line_segment([pos2(left, bottom), pos2(left, bottom - 4.0)], stroke);
            painter.line_segment([pos2(right, bottom), pos2(right, bottom - 4.0)], stroke);
        } else {
            painter.text(cell.center(), Align2::CENTER_CENTER, label, theme::font(), color);
        }
    }

    let inner = field.shrink2(vec2(8.0, 4.0));
    let painter = ui.painter_at(inner);
    let query = state.query();
    if query.is_empty() && !focused {
        painter.text(inner.left_center(), Align2::LEFT_CENTER, t("folder_search.placeholder"), theme::font(), theme::palette().comment);
        return requests;
    }
    let format = TextFormat { font_id: theme::font(), color: theme::palette().ink, ..Default::default() };
    let mut job = LayoutJob::default();
    job.append(query, 0.0, format.clone());
    if focused {
        job.append(preedit, 0.0, TextFormat { underline: Stroke::new(1.0, theme::palette().ink), ..format });
    }
    let galley = painter.layout_job(job);
    let size = galley.size();
    let left = inner.left() - (size.x + 2.0 - inner.width()).max(0.0);
    let top = inner.center().y - size.y / 2.0;
    if state.is_all_selected() {
        painter.rect_filled(Rect::from_min_size(pos2(left, top), size), 0.0, theme::palette().selection);
    }
    painter.galley(pos2(left, top), galley, theme::palette().ink);
    if focused {
        let caret = Rect::from_min_size(pos2(left + size.x, inner.top()), vec2(2.0, inner.height()));
        painter.rect_filled(caret, 0.0, theme::palette().ink);
        set_ime(ui.ctx(), field, caret);
    }
    requests
}

#[cfg(test)]
mod tests {
    use editor::Pos;

    use super::*;
    use crate::testing::{App, text_at};
    use crate::window::handler::Sink;

    fn query(app: &App) -> &QueryBox {
        &app.module::<FolderSearch>(NAME).query
    }

    /// Mở ô tìm, gõ `text`, Enter rồi quét xong.
    fn search(app: &mut App, text: &str) {
        app.command("view.search");
        app.input(Input::Text(text.into()));
        app.input(Input::Enter);
        app.scan();
    }

    fn selected(app: &App) -> Option<String> {
        app.gui.bench.borrow().editor().document().selected_text()
    }

    fn motion(motion: Motion, extend: bool) -> Input {
        Input::Move { motion, extend }
    }

    #[test]
    fn focused_box_turns_the_input_method_on() {
        let mut app = App::folder("ime");
        app.command("view.search");
        assert!(app.draw(Vec::new()).platform_output.ime.is_some());
    }

    #[test]
    fn clicking_the_box_takes_the_keyboard() {
        let mut app = App::folder("click-box");
        app.command("view.search");
        app.input(Input::Escape);
        assert_eq!(app.focus(), crate::file_view::NAME);
        app.draw(Vec::new());
        let status = text_at(&app.draw(Vec::new()), "Gõ rồi Enter để tìm").unwrap();
        app.click(pos2(40.0, status.y - 26.0));
        assert_eq!(app.focus(), NAME);
    }

    #[test]
    fn composed_text_is_drawn_in_the_box_but_not_saved_in_the_query() {
        let mut app = App::folder("compose");
        app.command("view.search");
        app.gui.shell.preedit_mut().push_str("vie");
        assert!(text_at(&app.draw(Vec::new()), "vie").is_some());
        assert_eq!(query(&app).query(), "");
    }

    #[test]
    fn search_box_is_prefilled_from_one_line_selection() {
        let mut app = App::file("prefill", "a.md");
        app.input(motion(Motion::End, false));
        app.input(Input::Enter);
        app.input(Input::Text("beta".into()));
        app.command("edit.selectAll");
        app.command("view.search");
        assert_eq!(query(&app).query(), "", "nhiều dòng thì không điền");
        app.command("view.explorer");
        app.command("view.explorer");
        app.input(motion(Motion::Up, false));
        app.input(motion(Motion::Home, false));
        app.input(motion(Motion::End, true));
        assert_eq!(selected(&app).as_deref(), Some("alpha"));
        app.command("view.search");
        assert_eq!(query(&app).query(), "alpha");
        app.input(Input::Text(" việt".into()));
        assert_eq!(query(&app).query(), "alpha việt");
    }

    #[test]
    fn search_finds_then_enter_opens_the_match_and_selects_it() {
        let mut app = App::folder("open-match");
        search(&mut app, "beta");
        assert_eq!(query(&app).search().unwrap().results().len(), 1);
        app.input(Input::Enter);
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
        assert_eq!(selected(&app).as_deref(), Some("beta"));
        assert_eq!(app.focus(), crate::file_view::NAME);
    }

    #[test]
    fn typing_again_cancels_the_old_search() {
        let mut app = App::folder("retype");
        app.command("view.search");
        app.input(Input::Text("a".into()));
        app.input(Input::Enter);
        app.input(Input::Text("l".into()));
        assert!(query(&app).search().is_none());
    }

    #[test]
    fn match_in_another_file_opens_a_new_tab_and_keeps_the_changed_one() {
        let mut app = App::file("new-tab", "a.md");
        app.input(Input::Text("X".into()));
        search(&mut app, "beta");
        app.input(Input::Enter);
        let bench = app.gui.bench.borrow();
        assert!(matches!(bench.overlay(), editor::Overlay::None), "mở tab mới không hỏi");
        assert_eq!(bench.tabs().len(), 2);
        assert_eq!(bench.editor().path(), Some(app.dir.join("b.md").as_path()));
        assert_eq!(bench.editor().document().selected_text(), Some("beta".into()));
        let first = bench.tabs().iter().next().unwrap();
        assert!(first.editor().document().is_modified(), "tab cũ còn nguyên thay đổi");
    }

    #[test]
    fn result_in_an_open_file_jumps_to_the_match() {
        let mut app = App::file("jump", "b.md");
        search(&mut app, "alpha");
        app.input(Input::Enter);
        assert_eq!(app.gui.bench.borrow().tabs().len(), 2, "a.md mở thành tab mới");
        // Đưa con trỏ đi chỗ khác, để không chọn nhầm từ vùng chọn còn sót lại.
        app.gui.bench.borrow_mut().click_tab(1);
        app.gui.bench.borrow_mut().click_text(Pos { line: 0, col: 0 }, false);
        app.gui.bench.borrow_mut().click_tab(0);
        app.show(NAME);
        app.input(Input::Enter);
        assert_eq!(app.path(), Some(app.dir.join("a.md")));
        assert_eq!(selected(&app), Some("alpha".into()), "file đã mở cũng phải chọn đúng chữ");
    }

    #[test]
    fn search_box_copy_cut_paste_and_select_all_work_on_the_query() {
        let mut app = App::folder("clipboard");
        app.command("view.search");
        app.input(Input::Text("alpha".into()));
        app.command("edit.selectAll");
        assert!(query(&app).is_all_selected());
        assert_eq!(app.command("edit.copy"), vec![Request::Copy("alpha".into())]);
        app.input(Input::Paste("beta".into()));
        assert_eq!(query(&app).query(), "beta", "dán khi đang chọn tất cả thì thay chữ cũ");
        assert!(!query(&app).is_all_selected());
        app.command("edit.selectAll");
        assert_eq!(app.command("edit.cut"), vec![Request::Copy("beta".into())]);
        assert_eq!(query(&app).query(), "");
    }

    #[test]
    fn search_box_select_all_is_cleared_by_typing_and_never_touches_the_editor() {
        let mut app = App::file("select-all", "a.md");
        app.command("view.search");
        app.input(Input::Text("x".into()));
        app.command("edit.selectAll");
        assert_eq!(selected(&app), None, "Ctrl+A không chọn văn bản");
        app.input(Input::Backspace);
        assert_eq!(query(&app).query(), "");
    }

    #[test]
    fn opening_a_result_leaves_the_settings_page() {
        let mut app = App::folder("from-settings");
        search(&mut app, "beta");
        app.command("settings.open");
        app.draw(Vec::new());
        let hit = text_at(&app.draw(Vec::new()), "    1  beta").unwrap();
        app.click(hit + vec2(5.0, 5.0));
        assert!(app.visible("settings"), "chuột không xuyên qua hộp nổi");
        assert_eq!(app.path(), None, "thư mục chưa mở file nào");
        app.input(Input::Escape);
        app.draw(Vec::new());
        let hit = text_at(&app.draw(Vec::new()), "    1  beta").unwrap();
        app.click(hit + vec2(5.0, 5.0));
        assert!(app.visible("file_view"));
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
    }

    #[test]
    fn whole_word_and_regex_toggles_change_the_next_search() {
        let mut app = App::folder("word-regex");
        app.command("view.search");
        app.draw(Vec::new());
        let word = text_at(&app.draw(Vec::new()), "ab").unwrap();
        app.click(word + vec2(5.0, 5.0));
        assert!(query(&app).whole_word());
        search(&mut app, "alph");
        assert!(query(&app).search().unwrap().results().is_empty());
        let regex = text_at(&app.draw(Vec::new()), ".*").unwrap();
        app.click(regex + vec2(5.0, 5.0));
        assert!(query(&app).regex());
        app.input(Input::Enter);
        app.scan();
        assert!(query(&app).search().unwrap().error().is_none());
    }

    #[test]
    fn a_bad_regex_is_reported_and_finds_nothing() {
        let mut app = App::folder("bad-regex");
        app.command("view.search");
        app.draw(Vec::new());
        let regex = text_at(&app.draw(Vec::new()), ".*").unwrap();
        app.click(regex + vec2(5.0, 5.0));
        search(&mut app, "(");
        let search = query(&app).search().unwrap();
        assert!(search.error().is_some());
        assert!(search.results().is_empty());
        app.draw(Vec::new());
    }

    #[test]
    fn case_toggle_changes_the_next_search_and_drops_the_old_one() {
        let mut app = App::folder("case");
        search(&mut app, "BETA");
        assert_eq!(query(&app).search().unwrap().results().len(), 1);
        app.draw(Vec::new());
        let button = text_at(&app.draw(Vec::new()), "Aa").unwrap();
        app.click(button + vec2(5.0, 5.0));
        assert!(query(&app).case_sensitive());
        assert!(query(&app).search().is_none());
        app.input(Input::Enter);
        app.scan();
        assert!(query(&app).search().unwrap().results().is_empty());
    }
}
