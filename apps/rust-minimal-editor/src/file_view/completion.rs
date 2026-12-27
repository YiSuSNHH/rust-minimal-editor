//! Vẽ danh sách gợi ý khi gõ, ngay dưới tên đang gõ.

use eframe::egui::{self, Align2, Color32, Id, Order, Pos2, Rect, Sense, pos2, vec2};
use editor::{Completing, CompletionKind};

use crate::theme;

const AREA: &str = "completion";
const ROWS: usize = 10;
const WIDTH: f32 = 520.0;

/// Nhãn ngắn của loại, và màu của nó.
fn badge(kind: CompletionKind) -> (&'static str, Color32) {
    let palette = theme::palette();
    match kind {
        CompletionKind::Function => ("fn", palette.function),
        CompletionKind::Variable => ("var", palette.ink),
        CompletionKind::Field => ("field", palette.ink),
        CompletionKind::Type => ("type", palette.type_name),
        CompletionKind::Module => ("mod", palette.type_name),
        CompletionKind::Constant => ("const", palette.number),
        CompletionKind::Keyword => ("key", palette.keyword),
        CompletionKind::File => ("file", palette.string),
        CompletionKind::Other => ("", palette.comment),
    }
}

/// Danh sách đang nằm trên cùng ở điểm `at`.
pub fn covers(ctx: &egui::Context, at: Pos2) -> bool {
    ctx.layer_id_at(at).is_some_and(|layer| layer.id == Id::new(AREA))
}

/// Vẽ danh sách cạnh `cursor`. Trả chỉ số của mục vừa được bấm chuột.
/// `note`: dòng nhắc ở cuối, khi chưa có server.
pub fn show(ctx: &egui::Context, list: &Completing, cursor: Rect, note: Option<&str>) -> Option<usize> {
    let font = theme::font();
    let (row, digit) = ctx.fonts_mut(|f| (f.row_height(&font).round() + 4.0, f.glyph_width(&font, '0')));
    let screen = ctx.content_rect();
    let height = list.len().min(ROWS) as f32 * row;
    let foot = if note.is_some() { row } else { 0.0 };
    let width = WIDTH.min(screen.width() - 16.0);
    let left = (cursor.left() - digit * (list.typed_len() as f32 + 6.0)).clamp(screen.left(), (screen.right() - width - 12.0).max(screen.left()));
    // Không đủ chỗ phía dưới thì hiện phía trên dòng.
    let below = cursor.bottom() + height + foot + 16.0 < screen.bottom();
    let anchor = pos2(left, if below { cursor.bottom() + 2.0 } else { cursor.top() - 2.0 });
    let mut clicked = None;
    egui::Area::new(Id::new(AREA))
        .order(Order::Foreground)
        .pivot(if below { Align2::LEFT_TOP } else { Align2::LEFT_BOTTOM })
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(4.0).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let scroll = Id::new("completion-top");
                // Dòng đầu đang hiện: cuộn vừa đủ để thấy mục đang chọn. Bánh xe chuột cuộn thêm.
                let last_top = list.len().saturating_sub(ROWS);
                let (mut top, seen) = ui.data(|data| data.get_temp::<(usize, (usize, usize))>(scroll)).unwrap_or_default();
                let selected = list.selected();
                let now = (selected, list.len());
                if seen != now {
                    top = top.clamp((selected + 1).saturating_sub(ROWS), selected);
                }
                let area = Rect::from_min_size(ui.cursor().min, vec2(width, height));
                if ui.rect_contains_pointer(area) {
                    let wheel = ui.input(|i| i.smooth_scroll_delta().y);
                    top = top.saturating_add_signed(-(wheel / row).round() as isize);
                }
                top = top.min(last_top);
                ui.data_mut(|data| data.insert_temp(scroll, (top, now)));
                for index in top..(top + ROWS).min(list.len()) {
                    let Some(item) = list.get(index) else {
                        continue;
                    };
                    let (rect, response) = ui.allocate_exact_size(vec2(width, row), Sense::click());
                    let palette = theme::palette();
                    if index == selected {
                        ui.painter().rect_filled(rect, 3.0, palette.selected_row);
                    } else if response.hovered() {
                        ui.painter().rect_filled(rect, 3.0, palette.current_line);
                    }
                    let painter = ui.painter().with_clip_rect(rect);
                    let (name, color) = badge(item.kind);
                    let small = egui::FontId::new(font.size * 0.8, font.family.clone());
                    painter.text(pos2(rect.left() + 4.0, rect.center().y), Align2::LEFT_CENTER, name, small.clone(), color);
                    let label = painter.text(
                        pos2(rect.left() + digit * 6.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &item.label,
                        font.clone(),
                        palette.ink,
                    );
                    // Phần giải thích nằm bên phải, và chỉ dùng chỗ còn trống.
                    let detail: String = item.detail.chars().take_while(|c| *c != '\n').take(120).collect();
                    let room = Rect::from_min_max(pos2(label.right() + digit * 2.0, rect.top()), rect.max);
                    let galley = painter.layout_no_wrap(detail, small, palette.comment);
                    let x = (rect.right() - 4.0 - galley.rect.width()).max(room.left());
                    let y = rect.center().y - galley.rect.height() / 2.0;
                    painter.with_clip_rect(room).galley(pos2(x, y), galley, palette.comment);
                    if response.clicked() {
                        clicked = Some(index);
                    }
                }
                if let Some(note) = note {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
                    let small = egui::FontId::new(font.size * 0.8, font.family.clone());
                    let color = theme::palette().comment;
                    ui.painter().with_clip_rect(rect).text(pos2(rect.left() + 4.0, rect.center().y), Align2::LEFT_CENTER, note, small, color);
                }
            });
        });
    clicked
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    use editor::{Completion, Diagnostic, Event, Family, LanguageServer, Pos, TextEdit};

    use super::*;
    use crate::testing::{App, text_at};
    use crate::window::domain::{Input, Motion};

    #[derive(Default)]
    struct Log {
        asked: Vec<(usize, Option<char>)>,
        resolved: Vec<u64>,
        events: Vec<Event>,
    }

    struct Fake(Rc<RefCell<Log>>);

    impl LanguageServer for Fake {
        fn open(&mut self, _: &Path, _: &str) {}
        fn change(&mut self, _: &Path, _: &str) {}
        fn save(&mut self, _: &Path) {}
        fn close(&mut self, _: &Path) {}
        fn actions(&mut self, _: &Path, _: Pos, _: &[Diagnostic]) {}
        fn define(&mut self, _: &Path, _: Pos) {}
        fn complete(&mut self, _: &Path, at: Pos, sign: Option<char>) {
            self.0.borrow_mut().asked.push((at.col, sign));
        }
        fn resolve_completion(&mut self, _: &Path, id: u64) {
            self.0.borrow_mut().resolved.push(id);
        }
        fn triggers(&self) -> &[char] {
            &['.', ':', '(', '"']
        }
        fn run(&mut self, _: u64) {}
        fn poll(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.0.borrow_mut().events)
        }
    }

    fn item(id: u64, label: &str) -> Completion {
        Completion {
            id,
            label: label.into(),
            detail: format!("chi tiết {label}"),
            kind: CompletionKind::Function,
            filter: label.into(),
            sort: label.into(),
            insert: label.into(),
            range: None,
            imports: false,
            extra: Vec::new(),
        }
    }

    /// File Rust trống với một server giả.
    fn started(tag: &str) -> (App, Rc<RefCell<Log>>) {
        let mut app = App::folder(tag);
        std::fs::write(app.dir.join("m.rs"), "\n").unwrap();
        app.open("m.rs");
        let log = Rc::new(RefCell::new(Log::default()));
        app.gui.hub.borrow_mut().languages.start(Family::Rust, Box::new(Fake(Rc::clone(&log))));
        app.draw(Vec::new());
        (app, log)
    }

    fn write(app: &mut App, text: &str) {
        for c in text.chars() {
            app.input(Input::Text(c.into()));
        }
    }

    fn answer(app: &mut App, log: &Rc<RefCell<Log>>, event: Event) -> egui::FullOutput {
        log.borrow_mut().events.push(event);
        {
            let bench = app.gui.bench.borrow();
            app.gui.hub.borrow_mut().languages.poll(&app.dir, &bench.documents());
        }
        app.draw(Vec::new());
        app.draw(Vec::new())
    }

    fn list(items: &[&str], incomplete: bool) -> Event {
        let items = items.iter().enumerate().map(|(id, label)| item(id as u64, label)).collect();
        Event::Completions { items, incomplete }
    }

    fn down() -> Input {
        Input::Move { motion: Motion::Down, extend: false }
    }

    #[test]
    fn typing_shows_matching_names_and_enter_or_tab_inserts_the_chosen_one() {
        let (mut app, log) = started("suggest-basic");
        write(&mut app, "pu");
        assert_eq!(log.borrow().asked, [(1, None)], "chờ trả lời thì không hỏi dồn");
        let output = answer(&mut app, &log, list(&["push", "push_str", "pop"], false));
        assert!(text_at(&output, "push_str").is_some());
        assert!(text_at(&output, "pop").is_none(), "không khớp chữ đang gõ thì không hiện");
        app.input(down());
        app.input(Input::Enter);
        assert_eq!(app.text(), "push_str\n");
        assert!(text_at(&app.draw(Vec::new()), "push").is_none(), "chèn xong thì đóng");
        app.press("ctrl+z");
        assert_eq!(app.text(), "pu\n", "chèn là một bước hoàn tác");
        app.input(Input::Text("s".into()));
        answer(&mut app, &log, list(&["push"], false));
        app.input(Input::Tab);
        assert_eq!(app.text(), "push\n");
        app.input(Input::Enter);
        assert_eq!(app.text(), "push\n\n", "danh sách đã đóng thì Enter xuống dòng");
    }

    #[test]
    fn a_complete_list_is_filtered_here_and_an_incomplete_one_is_asked_again() {
        let (mut app, log) = started("suggest-again");
        write(&mut app, "p");
        answer(&mut app, &log, list(&["push", "pop"], false));
        write(&mut app, "u");
        assert_eq!(log.borrow().asked.len(), 1, "danh sách đủ thì chỉ lọc tại chỗ");
        app.input(Input::Backspace);
        assert!(text_at(&app.draw(Vec::new()), "pop").is_some(), "xóa bớt thì hiện lại");
        app.input(Input::Backspace);
        assert!(text_at(&app.draw(Vec::new()), "pop").is_none(), "xóa hết tên thì đóng");
        write(&mut app, "p");
        answer(&mut app, &log, list(&["push"], true));
        write(&mut app, "us");
        assert_eq!(log.borrow().asked, [(1, None), (1, None), (2, None)]);
        answer(&mut app, &log, list(&["push"], true));
        assert_eq!(log.borrow().asked.last(), Some(&(3, None)), "trả lời của chữ cũ thì hỏi lại cho chữ mới");
        answer(&mut app, &log, list(&["push"], true));
        assert_eq!(log.borrow().asked.len(), 4, "đã đúng chỗ thì thôi");
    }

    #[test]
    fn enter_on_a_name_already_typed_makes_a_new_line() {
        let (mut app, log) = started("suggest-enter");
        write(&mut app, "pop");
        answer(&mut app, &log, list(&["pop"], false));
        app.input(Input::Enter);
        assert_eq!(app.text(), "pop\n\n");
    }

    #[test]
    fn signs_open_the_list_only_where_they_mean_something() {
        let (mut app, log) = started("suggest-signs");
        write(&mut app, "1 ");
        write(&mut app, "(");
        write(&mut app, ":");
        assert!(log.borrow().asked.is_empty(), "số, dấu ngoặc và một dấu hai chấm thì không");
        write(&mut app, ":");
        assert_eq!(log.borrow_mut().asked.pop(), Some((5, Some(':'))));
        write(&mut app, " // ghi.chu");
        assert!(log.borrow().asked.is_empty(), "trong ghi chú thì không");
    }

    #[test]
    fn escape_the_mouse_and_other_commands_close_the_list() {
        let (mut app, log) = started("suggest-close");
        for close in 0..3 {
            write(&mut app, " p");
            let output = answer(&mut app, &log, list(&["push"], false));
            assert!(text_at(&output, "push").is_some());
            match close {
                0 => app.input(Input::Escape),
                1 => app.click(pos2(600.0, 500.0)),
                _ => {
                    app.press("ctrl+f");
                }
            }
            assert!(text_at(&app.draw(Vec::new()), "push").is_none(), "{close}");
        }
    }

    #[test]
    fn a_click_inserts_the_name_and_leaves_the_cursor_after_it() {
        let (mut app, log) = started("suggest-click");
        write(&mut app, "p");
        let output = answer(&mut app, &log, list(&["pop", "push"], false));
        app.click(text_at(&output, "push").unwrap() + vec2(4.0, 4.0));
        write(&mut app, "(");
        assert_eq!(app.text(), "push(\n");
    }

    #[test]
    fn a_name_from_another_file_brings_its_import_line() {
        let (mut app, log) = started("suggest-import");
        write(&mut app, "x\n");
        app.input(Input::Enter);
        write(&mut app, "Hash");
        let far = Completion { imports: true, ..item(7, "HashMap") };
        answer(&mut app, &log, Event::Completions { items: vec![far.clone()], incomplete: false });
        app.input(Input::Enter);
        assert_eq!(log.borrow().resolved, [7]);
        // Gõ tiếp trước khi server trả lời.
        write(&mut app, "::n");
        let top = Pos::default();
        let import = vec![TextEdit { start: top, end: top, text: "use a::HashMap;\n".into() }];
        answer(&mut app, &log, Event::Import(import.clone()));
        assert_eq!(app.text(), "use a::HashMap;\nx\nHashMap::n\n");
        let output = answer(&mut app, &log, list(&["new"], false));
        assert!(text_at(&output, "new").is_some(), "danh sách mới vẫn đi theo dòng vừa bị đẩy xuống");
        app.input(Input::Tab);
        assert_eq!(app.text(), "use a::HashMap;\nx\nHashMap::new\n");
        // Phần phía trên đã đổi thì không chèn bừa.
        write(&mut app, " H");
        answer(&mut app, &log, Event::Completions { items: vec![far], incomplete: false });
        app.input(Input::Tab);
        app.gui.bench.borrow_mut().text_mut().goto(top);
        write(&mut app, "/");
        let before = app.text();
        answer(&mut app, &log, Event::Import(import));
        assert_eq!(app.text(), before);
    }

    #[test]
    fn suggestions_can_be_turned_off_but_still_opened_by_key() {
        let (mut app, log) = started("suggest-off");
        app.set("preferences.suggest", "false");
        write(&mut app, "p");
        assert!(log.borrow().asked.is_empty());
        app.press("ctrl+space");
        assert_eq!(log.borrow().asked.len(), 1);
        answer(&mut app, &log, list(&[], false));
        assert_eq!(app.message(), crate::i18n::t("language.no_suggestion"));
        app.open("a.md");
        app.press("ctrl+space");
        assert_eq!(app.message(), crate::i18n::t("language.no_server"));
    }

    #[test]
    fn a_long_list_draws_only_a_page_and_follows_the_selection() {
        let (mut app, log) = started("suggest-long");
        let names: Vec<String> = (100..180).map(|n| format!("p{n}")).collect();
        write(&mut app, "p");
        let output = answer(&mut app, &log, list(&names.iter().map(String::as_str).collect::<Vec<_>>(), false));
        assert!(text_at(&output, "p109").is_some() && text_at(&output, "p110").is_none());
        for _ in 0..12 {
            app.input(down());
        }
        let output = app.draw(Vec::new());
        assert!(text_at(&output, "p112").is_some() && text_at(&output, "p102").is_none());
    }

    #[test]
    fn without_a_server_a_php_throw_is_still_suggested_and_the_list_says_why_it_is_short() {
        let mut app = App::folder("suggest-alone");
        std::fs::write(app.dir.join("m.php"), "<?php\n").unwrap();
        app.open("m.php");
        app.gui.hub.borrow_mut().languages.names.classes = vec!["OverflowException".into(), "PDO".into()];
        app.draw(Vec::new());
        app.input(Input::Move { motion: Motion::End, extend: false });
        app.input(Input::Enter);
        for (typed, want) in [("thr", "throw"), (" ne", "new"), (" Over", "OverflowException")] {
            write(&mut app, typed);
            app.draw(Vec::new());
            assert!(text_at(&app.draw(Vec::new()), want).is_some(), "{typed}");
            app.input(Input::Tab);
        }
        assert_eq!(app.text(), "<?php\nthrow new OverflowException\n");
        app.input(Input::Enter);
        write(&mut app, "ret");
        let off = crate::i18n::tf("language.off", &["PHP"]);
        let output = app.draw(Vec::new());
        assert!(text_at(&output, &crate::i18n::tf("language.basic", &[&off])).is_some(), "nói cách có gợi ý đầy đủ");
        assert!(text_at(&output, &off).is_some(), "thanh trạng thái có đúng chữ đó");
    }

    #[test]
    fn php_words_show_at_once_and_stay_when_the_server_answers() {
        let (mut app, log) = started("suggest-php-server");
        std::fs::write(app.dir.join("m.php"), "").unwrap();
        app.open("m.php");
        app.gui.hub.borrow_mut().languages.start(Family::Php, Box::new(Fake(Rc::clone(&log))));
        write(&mut app, "ret");
        app.draw(Vec::new());
        assert!(text_at(&app.draw(Vec::new()), "return").is_some(), "không phải chờ server");
        let output = answer(&mut app, &log, list(&["retry", "return"], true));
        assert!(text_at(&output, "retry").is_some() && text_at(&output, "return").is_some());
        app.input(Input::Tab);
        assert_eq!(app.text(), "retry");
    }
}
