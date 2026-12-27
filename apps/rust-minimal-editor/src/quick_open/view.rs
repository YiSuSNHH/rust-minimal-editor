use crate::i18n::t;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Frame as Fill, Label, RichText};
use editor::{FileIndex, QuickEdit};

use crate::shared::{self, Shared};
use crate::window::view::{prompt_panel, text_field};
use crate::theme;
use crate::window::domain::{Input, Motion, Request};
use crate::window::engine::{Frame, Module};

pub const NAME: &str = "quick_open";
/// Số dòng kết quả hiện cùng lúc, còn lại thì cuộn bằng phím lên xuống.
const ROWS: usize = 12;

struct State {
    index: FileIndex,
    query: String,
    selected: usize,
}

impl State {
    fn results(&self) -> Vec<PathBuf> {
        editor::quick_ranked(Some(&self.index), &self.query)
    }
}

pub struct QuickOpen {
    bench: Shared,
    state: Option<State>,
}

impl QuickOpen {
    pub fn new(bench: Shared) -> Self {
        Self { bench, state: None }
    }
}

impl Module for QuickOpen {
    #[cfg(test)]
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        (name == "file.quickOpen").then(|| {
            self.bench.borrow_mut().other_key();
            let open = self.state.is_some();
            vec![if open { Request::Close(NAME.into()) } else { Request::Show(NAME.into()) }]
        })
    }

    fn accepts(&self, command: &str) -> bool {
        command == "file.quickOpen"
    }

    fn activated(&mut self) {
        let bench = self.bench.borrow();
        let index = FileIndex::new(bench.root().to_path_buf());
        self.state = Some(State { index, query: String::new(), selected: 0 });
    }

    fn dismissed(&mut self) {
        self.state = None;
    }

    /// Quét thêm một thư mục. Khung gọi lại tới khi hết giờ của khung hình.
    fn tick(&mut self) -> bool {
        let bench = self.bench.borrow();
        self.state.as_mut().is_some_and(|state| !state.index.step(bench.store(), 1))
    }

    fn handle(&mut self, input: &Input) -> Vec<Request> {
        self.bench.borrow_mut().other_key();
        let Some(state) = self.state.as_mut() else {
            return Vec::new();
        };
        let edit = match input {
            Input::Escape => return vec![Request::Close(NAME.into())],
            Input::Enter => {
                let Some(path) = state.results().get(state.selected).cloned() else {
                    return Vec::new();
                };
                self.bench.borrow_mut().open_path(path);
                let mut requests = vec![Request::Close(NAME.into())];
                requests.extend(shared::follow_up(&self.bench));
                return requests;
            }
            Input::Text(text) | Input::Paste(text) => QuickEdit::Type(text.clone()),
            Input::Backspace => QuickEdit::Backspace,
            Input::Move { motion: Motion::Up, .. } => QuickEdit::Up,
            Input::Move { motion: Motion::Down, .. } => QuickEdit::Down,
            _ => return Vec::new(),
        };
        let index = &state.index;
        let (query, selected) =
            editor::quick_next_state(std::mem::take(&mut state.query), state.selected, &edit, |query| {
                editor::quick_ranked(Some(index), query).len()
            });
        state.query = query;
        state.selected = selected;
        Vec::new()
    }

    /// Danh sách file khớp ở trên, ô gõ ở dưới. Dòng được chọn có nền riêng.
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn Frame) -> Vec<Request> {
        if let Some(state) = &self.state {
            let root: &Path = state.index.root();
            let results = state.results();
            prompt_panel(ui, "quick_open", |ui| {
                if results.is_empty() {
                    ui.add(Label::new(t("quick_open.no_match")).selectable(false));
                }
                for at in visible_rows(state.selected, results.len(), ROWS) {
                    let file = &results[at];
                    let shown = file.strip_prefix(root).unwrap_or(file).display().to_string();
                    let color = if at == state.selected { theme::palette().selected_row } else { theme::palette().background };
                    Fill::new().fill(color).show(ui, |ui| {
                        ui.add(Label::new(RichText::new(shown)).selectable(false).truncate());
                    });
                }
                text_field(ui, t("quick_open.label"), &state.query, frame.preedit());
            });
        }
        Vec::new()
    }
}

/// Các chỉ số đang hiện: bắt đầu từ đầu, trượt xuống vừa đủ để dòng `selected` nằm trong khung.
fn visible_rows(selected: usize, total: usize, rows: usize) -> std::ops::Range<usize> {
    let first = (selected + 1).saturating_sub(rows);
    first..(first + rows).min(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{App, text_at};
    use crate::window::handler::Sink;

    fn state(app: &App) -> &State {
        app.module::<QuickOpen>(NAME).state.as_ref().expect("hộp đang mở")
    }

    fn open(app: &mut App) {
        app.command("file.quickOpen");
        app.scan();
    }

    fn down() -> Input {
        Input::Move { motion: Motion::Down, extend: false }
    }

    #[test]
    fn selected_row_stays_visible_past_the_twelfth() {
        assert_eq!(visible_rows(0, 50, 12), 0..12);
        assert_eq!(visible_rows(11, 50, 12), 0..12);
        assert_eq!(visible_rows(12, 50, 12), 1..13, "dòng 13 phải thấy được");
        assert!(visible_rows(49, 50, 12).contains(&49));
        assert_eq!(visible_rows(49, 50, 12), 38..50);
        assert_eq!(visible_rows(3, 5, 12), 0..5);
        assert_eq!(visible_rows(0, 0, 12), 0..0);
    }

    #[test]
    fn quick_open_finds_a_file_by_loose_letters_and_opens_it_in_a_new_tab() {
        let mut app = App::file("quick", "a.md");
        open(&mut app);
        assert_eq!(state(&app).results().len(), 2);
        app.input(Input::Text("b".into()));
        assert_eq!(state(&app).results(), vec![app.dir.join("b.md")]);
        app.input(Input::Enter);
        assert!(!app.visible(NAME));
        assert_eq!(app.gui.bench.borrow().tabs().len(), 2);
        assert_eq!(app.path(), Some(app.dir.join("b.md")));
    }

    #[test]
    fn quick_open_moves_the_selection_and_escape_closes_it() {
        let mut app = App::file("quick-move", "a.md");
        open(&mut app);
        app.input(down());
        app.input(down());
        assert_eq!(state(&app).selected, 1, "không xuống quá cuối danh sách");
        app.input(Input::Escape);
        assert!(!app.visible(NAME));
        assert_eq!(app.path(), Some(app.dir.join("a.md")), "Esc không mở file nào");
    }

    #[test]
    fn other_commands_wait_while_quick_open_is_showing() {
        let mut app = App::file("quick-wait", "a.md");
        open(&mut app);
        app.command("tab.close");
        assert!(app.visible(NAME));
        assert_eq!(app.gui.bench.borrow().tabs().len(), 1);
        app.command("file.quickOpen");
        assert!(!app.visible(NAME));
    }

    #[test]
    fn composed_text_is_drawn_in_the_quick_open_box() {
        let mut app = App::file("quick-ime", "a.md");
        open(&mut app);
        app.gui.shell.preedit_mut().push_str("vie");
        assert!(text_at(&app.draw(Vec::new()), "Mở nhanh: vie").is_some());
        assert_eq!(state(&app).query, "");
    }
}
