//! Trang cài đặt, tự sinh từ danh sách lệnh, các mục cài đặt và các chỗ cắm được. Đổi là ghi file ngay.

use crate::i18n::{label, t, tf};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use eframe::egui::{self, ComboBox, DragValue, Frame, ScrollArea, TextEdit};
use yisus_core_entity::{Value, ValueType};

use super::engine;
use super::service::Settings as Store;
use crate::keymap::{COMMANDS, Keys};
use crate::shared::Shared;
use crate::theme;
use crate::window::domain::{Input, Request};
use crate::window::engine::{Frame as ShellFrame, Module, Placement};

pub const NAME: &str = "settings";

/// Quá số giây này thì phải bấm xác nhận lại từ đầu.
const CONFIRM_SECS: f64 = 5.0;

pub struct SettingsPage {
    pub bench: Shared,
    pub store: Rc<RefCell<Store>>,
    pub keys: Keys,
    /// Thư mục cấu hình. `None` khi không tìm thấy `HOME`.
    pub config_dir: Option<PathBuf>,
    filter: String,
    /// Chuỗi đang gõ vào một ô chữ, chỉ ghi khi rời ô.
    draft: Option<(String, String)>,
    /// Lúc bấm nút xóa lịch sử lần đầu. Lần bấm thứ hai trong `CONFIRM_SECS` mới xóa.
    clearing: Option<f64>,
}

impl SettingsPage {
    pub fn new(bench: Shared, store: Rc<RefCell<Store>>, keys: Keys, config_dir: Option<PathBuf>) -> Self {
        Self { bench, store, keys, config_dir, filter: String::new(), draft: None, clearing: None }
    }

    /// Đặt một cài đặt, ghi file, và nhờ khung báo cho module nhận nó.
    pub fn set(&mut self, full: &str, text: &str) -> Vec<Request> {
        let changed = self.store.borrow_mut().set(full, text);
        match changed {
            Ok(changed) => {
                if full == "appearance.language"
                    && let Some(language) = crate::i18n::Language::from_code(text)
                {
                    crate::i18n::set(language);
                }
                self.bench.borrow_mut().other_key();
                self.write(engine::write_settings, t("settings.what_settings"));
                vec![Request::Configure { name: changed.module, key: changed.key, value: changed.value }]
            }
            Err(error) => {
                self.bench.borrow_mut().report(error.to_string());
                Vec::new()
            }
        }
    }

    fn write(&self, save: impl FnOnce(&std::path::Path, &Store) -> std::io::Result<()>, what: &str) {
        let result = match &self.config_dir {
            Some(dir) => save(dir, &self.store.borrow()).map_err(|error| tf("settings.save_failed", &[what, &error.to_string()])),
            None => Err(t("notice.no_home").into()),
        };
        if let Err(error) = result {
            self.bench.borrow_mut().report(error);
        }
    }

    pub fn move_module(&mut self, module: &str, plug: &str) -> Vec<Request> {
        let Some((target, slot)) = plug.split_once('.') else {
            return Vec::new();
        };
        self.bench.borrow_mut().other_key();
        self.write(|dir, _| engine::write_layout(dir, module, plug), t("settings.what_layout"));
        vec![Request::Place { name: module.into(), target: target.into(), slot: slot.into() }]
    }

    fn page(&mut self, ui: &mut egui::Ui, frame: &mut dyn ShellFrame) -> Vec<Request> {
        let mut requests = Vec::new();
        ui.add_space(8.0);
        ui.label(egui::RichText::new(t("settings.title")).font(theme::bold_font()).size(18.0));
        ui.label(
            egui::RichText::new(t("settings.hint"))
                .color(theme::palette().comment),
        );
        ui.add_space(12.0);
        self.shortcuts(ui);

        let mut group = String::new();
        let fields: Vec<(String, String, String, ValueType)> = self
            .store
            .borrow()
            .fields()
            .iter()
            .map(|field| (field.group.clone(), field.full.clone(), label(&field.title), field.value_type.clone()))
            .collect();
        for (this_group, full, title, value_type) in fields {
            if this_group != group {
                ui.add_space(16.0);
                section(ui, if this_group == "appearance" { t("settings.appearance") } else { t("settings.preferences") });
                group = this_group;
            }
            let current = self.store.borrow().text(&full);
            if let Some(value) = self.row(ui, frame, &full, &title, &value_type, current) {
                requests.extend(self.set(&full, &value));
            }
            if full == "preferences.keep_history" {
                self.clear_history(ui);
            }
        }

        ui.add_space(16.0);
        section(ui, t("settings.layout"));
        for place in frame.places() {
            if let Some(plug) = place_row(ui, &place) {
                requests.extend(self.move_module(&place.name, &plug));
            }
        }
        requests
    }

    /// Nút xóa lịch sử hoàn tác trên đĩa. Xóa rồi không lấy lại được nên phải bấm hai lần.
    fn clear_history(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        self.clearing = self.clearing.filter(|since| now - since < CONFIRM_SECS);
        let text = if self.clearing.is_some() { t("settings.clear_history_confirm") } else { t("settings.clear_history") };
        if ui.button(text).clicked() {
            if self.clearing.take().is_some() {
                self.bench.borrow_mut().clear_histories();
            } else {
                self.clearing = Some(now);
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(CONFIRM_SECS));
            }
        }
    }

    /// Một ô nhập theo kiểu. Trả giá trị mới khi người dùng vừa đổi.
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        frame: &mut dyn ShellFrame,
        full: &str,
        title: &str,
        value_type: &ValueType,
        current: String,
    ) -> Option<String> {
        let mut next = None;
        ui.horizontal(|ui| match value_type {
            ValueType::Flag => {
                let mut checked = current == "true";
                if ui.checkbox(&mut checked, title).changed() {
                    next = Some(checked.to_string());
                }
            }
            ValueType::Number { min, max } => {
                ui.label(format!("{title}:"));
                let mut number: i64 = current.parse().unwrap_or(*min);
                if ui.add(DragValue::new(&mut number).range(*min..=*max)).changed() {
                    next = Some(number.to_string());
                }
            }
            ValueType::Choice(options) => {
                ui.label(format!("{title}:"));
                ComboBox::from_id_salt(full).selected_text(&current).show_ui(ui, |ui| {
                    for option in options {
                        let value = match &option.value {
                            Value::Text(text) => text.clone(),
                            Value::Number(number) => number.to_string(),
                            Value::Flag(flag) => flag.to_string(),
                        };
                        if ui.selectable_label(current == value, label(&option.title)).clicked() {
                            next = Some(value);
                        }
                    }
                });
            }
            ValueType::Text | ValueType::Color => {
                ui.label(format!("{title}:"));
                match frame.suggestions(full) {
                    Some(choices) => {
                        let shown = if current.is_empty() { t("settings.default_font") } else { &current };
                        ComboBox::from_id_salt(full).selected_text(shown).height(320.0).show_ui(ui, |ui| {
                            if ui.selectable_label(current.is_empty(), t("settings.default_font")).clicked() {
                                next = Some(String::new());
                            }
                            for choice in &choices {
                                if ui.selectable_label(&current == choice, choice).clicked() {
                                    next = Some(choice.clone());
                                }
                            }
                        });
                        if choices.is_empty() {
                            ui.label(egui::RichText::new(t("settings.no_fc_list")).color(theme::palette().comment));
                        }
                    }
                    None => {
                        if self.draft.as_ref().is_none_or(|(key, _)| key != full) {
                            self.draft = Some((full.to_string(), current));
                        }
                        let Some((_, text)) = self.draft.as_mut() else {
                            return;
                        };
                        let response = ui.add(TextEdit::singleline(text).desired_width(200.0));
                        if response.lost_focus() {
                            next = Some(text.clone());
                            self.draft = None;
                        }
                    }
                }
            }
        });
        next
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui) {
        section(ui, t("settings.shortcuts"));
        ui.horizontal(|ui| {
            ui.label(t("settings.filter_label"));
            ui.add(TextEdit::singleline(&mut self.filter).desired_width(240.0).hint_text(t("settings.filter_hint")));
        });
        let needle = self.filter.to_lowercase();
        for command in COMMANDS {
            let mut state = self.keys.borrow_mut();
            let chords: Vec<String> = state.keymap.chords_of(command.name).iter().map(ToString::to_string).collect();
            let text = format!("{} {}", command.title(), chords.join(" ")).to_lowercase();
            if !needle.is_empty() && !text.contains(&needle) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.add_sized([200.0, 20.0], egui::Label::new(command.title()));
                let shown = if chords.is_empty() { t("settings.no_key").to_string() } else { chords.join(", ") };
                ui.add_sized([180.0, 20.0], egui::Label::new(egui::RichText::new(shown).font(theme::font())));
                if state.capture == Some(command.name) {
                    let hint = egui::RichText::new(t("settings.capture_hint"));
                    ui.label(hint.color(theme::palette().match_selected));
                    if ui.button(t("settings.cancel")).clicked() {
                        state.capture = None;
                    }
                } else {
                    if ui.button(t("settings.assign")).clicked() {
                        state.begin_capture(command.name);
                    }
                    if ui.button(t("settings.reset")).clicked() {
                        state.reset(command.name);
                    }
                }
            });
        }
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.label(egui::RichText::new(title).font(theme::bold_font()).size(15.0));
    ui.separator();
}

/// Trả chỗ cắm mới dạng `module.ổ` khi người dùng vừa chọn.
fn place_row(ui: &mut egui::Ui, place: &Placement) -> Option<String> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.label(format!("{}:", place.title));
        ComboBox::from_id_salt(&place.name).selected_text(&place.current).show_ui(ui, |ui| {
            for option in &place.options {
                if ui.selectable_label(option == &place.current, option).clicked() && option != &place.current {
                    chosen = Some(option.clone());
                }
            }
        });
    });
    chosen
}

impl Module for SettingsPage {
    #[cfg(test)]
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    /// Hộp nổi giữa cửa sổ, đè lên văn bản đang mở bên dưới. Văn bản không bị đổi chỗ nên luôn có mặt.
    fn view(&mut self, ui: &mut egui::Ui, frame: &mut dyn ShellFrame) -> Vec<Request> {
        let mut requests = Vec::new();
        let screen = ui.ctx().content_rect().size();
        let width = (screen.x * 0.8).clamp(360.0, 960.0);
        let height = (screen.y * 0.85).max(240.0);
        egui::Modal::new(egui::Id::new(NAME)).frame(Frame::new().fill(theme::palette().background).inner_margin(12.0)).show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.set_height(height);
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| requests = self.page(ui, frame));
        });
        requests
    }

    fn modal(&self) -> bool {
        true
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        match name {
            "settings.open" => {
                self.bench.borrow_mut().other_key();
                Some(vec![Request::Toggle(NAME.into())])
            }
            // Công tắc trong menu của explorer: đổi cài đặt và ghi file như trang này làm.
            "explorer.follow" => {
                let on = self.store.borrow().text("preferences.follow_file") == "true";
                Some(self.set("preferences.follow_file", if on { "false" } else { "true" }))
            }
            _ => None,
        }
    }

    /// Hộp nổi đang mở thì chỉ nhận lệnh mở chính nó. Các lệnh khác (sửa, mở explorer, lưu) bị từ chối,
    /// nên không đóng hộp và không chạm tới văn bản bên dưới.
    fn accepts(&self, command: &str) -> bool {
        command == "settings.open"
    }

    /// Đang gán phím thì Escape chỉ hủy gán, không thì về văn bản.
    fn handle(&mut self, input: &Input) -> Vec<Request> {
        self.bench.borrow_mut().other_key();
        if *input != Input::Escape || self.keys.borrow_mut().capture.take().is_some() {
            return Vec::new();
        }
        vec![Request::Show(crate::file_view::NAME.into())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{App, text_at};

    #[test]
    fn settings_page_blocks_editing_and_escape_returns() {
        let mut app = App::file("settings-block", "a.md");
        app.command("settings.open");
        assert!(app.visible(NAME) && app.visible("file_view"), "văn bản vẫn ở đó, bên dưới hộp");
        app.input(Input::Text("x".into()));
        app.command("edit.selectAll");
        app.command("edit.cut");
        assert_eq!(app.text(), "alpha\n");
        app.input(Input::Escape);
        assert!(app.visible("file_view") && !app.visible(NAME));
        app.command("settings.open");
        app.command("settings.open");
        assert!(app.visible("file_view"));
        assert_eq!(app.focus(), "file_view");
    }

    #[test]
    fn capture_rebinds_and_reports_the_command_that_lost_the_chord() {
        let mut app = App::with_config("settings-capture");
        app.gui.keymap.borrow_mut().begin_capture("file.save");
        app.press("ctrl+shift+f");
        let chord = crate::keymap::KeyChord::parse("ctrl+shift+f").unwrap();
        assert_eq!(app.gui.keymap.borrow().capture, None);
        assert_eq!(app.gui.keymap.borrow().keymap.lookup(&chord), Some("file.save"));
        assert!(app.message().contains("Tìm kiếm"), "{}", app.message());
        // Phím mới đã thành phím của lệnh lưu, nên bấm nó thì lưu chứ không mở tìm kiếm.
        app.press("ctrl+shift+f");
        assert!(!app.visible("folder_search"));
    }

    #[test]
    fn escape_cancels_capture_but_keeps_the_settings_page() {
        let mut app = App::file("settings-escape", "a.md");
        app.command("settings.open");
        app.gui.keymap.borrow_mut().begin_capture("edit.undo");
        app.input(Input::Escape);
        assert_eq!(app.gui.keymap.borrow().capture, None);
        assert!(app.visible(NAME));
    }

    #[test]
    fn the_language_is_vietnamese_by_default_and_switches_at_once() {
        use crate::i18n::{self as language, Language};
        let mut app = App::with_config("settings-language");
        assert_eq!(language::current(), Language::Vn);
        app.command("view.explorer");
        app.command("settings.open");
        app.draw(Vec::new());
        let shown = app.draw(Vec::new());
        assert!(text_at(&shown, "Cài đặt").is_some());
        assert!(text_at(&shown, "TÌM KIẾM").is_some());
        app.set("appearance.language", "en");
        assert_eq!(language::current(), Language::En);
        assert!(text_at(&app.draw(Vec::new()), "Settings").is_some());
        assert!(text_at(&app.draw(Vec::new()), "Shortcuts").is_some());
        let written = std::fs::read_to_string(app.config_dir().join("settings.toml")).unwrap();
        assert!(written.contains("language = \"en\""), "{written}");
        // Tên lấy từ registry (cài đặt, module) cũng đổi ngay, không cần mở lại app.
        // Lọc hết danh sách lệnh để các nhóm sau nằm trong màn hình thử.
        app.gui.shell.module_mut::<SettingsPage>(NAME).unwrap().filter = "no such command".into();
        app.draw(Vec::new());
        let shown = app.draw(Vec::new());
        assert!(text_at(&shown, "Font size:").is_some());
        assert!(text_at(&shown, "Cỡ chữ:").is_none());
        // Nút chuyển ở sidebar lấy tên module từ registry.
        assert!(text_at(&shown, "SEARCH").is_some());
        assert!(text_at(&shown, "TÌM KIẾM").is_none());
        app.set("appearance.language", "vn");
        assert_eq!(language::current(), Language::Vn);
        assert!(text_at(&app.draw(Vec::new()), "Cỡ chữ:").is_some());
    }

    #[test]
    fn the_saved_language_is_read_before_the_window_is_built() {
        use crate::i18n::Language;
        let app = App::with_settings_file("settings-language-start", "[appearance]\nlanguage = \"en\"\n");
        assert_eq!(crate::settings::engine::language(&app.config_dir()), Some(Language::En));
        let missing = App::with_config("settings-language-missing");
        assert_eq!(crate::settings::engine::language(&missing.config_dir()), None);
    }

    #[test]
    fn bad_setting_keeps_the_old_value_and_is_reported() {
        let mut app = App::with_config("settings-bad");
        app.set("appearance.font_size", "99");
        assert_eq!(app.setting("appearance.font_size"), "15");
        assert!(app.message().contains("không hợp lệ"), "{}", app.message());
        app.set("appearance.font_size", "20");
        assert_eq!(app.setting("appearance.font_size"), "20");
        let written = std::fs::read_to_string(app.config_dir().join("settings.toml")).unwrap();
        assert!(written.contains("font_size = 20"), "{written}");
        assert_eq!(app.gui.shell.values("theme").get("font_size"), Some(&Value::Number(20)));
    }

    #[test]
    fn the_page_lists_every_group_and_moves_the_sidebar() {
        let mut app = App::with_config("settings-layout");
        app.command("settings.open");
        // Lọc hết danh sách lệnh để các nhóm sau nằm trong màn hình thử.
        app.gui.shell.module_mut::<SettingsPage>(NAME).unwrap().filter = "không có lệnh này".into();
        app.draw(Vec::new());
        let output = app.draw(Vec::new());
        for title in ["Phím tắt", "Giao diện", "Preference"] {
            assert!(text_at(&output, title).is_some(), "{title}");
        }
        app.move_module("sidebar", "window.right");
        app.command("view.explorer");
        assert!(app.visible(NAME) && !app.visible("explorer"), "hộp đang mở thì lệnh khác bị từ chối");
        app.input(Input::Escape);
        app.command("view.explorer");
        app.draw(Vec::new());
        let output = app.draw(Vec::new());
        assert!(text_at(&output, "EXPLORER").unwrap().x > 500.0);
        let layout = std::fs::read_to_string(app.config_dir().join("layout.json")).unwrap();
        assert!(layout.contains("window.right"), "{layout}");
    }

    #[test]
    fn settings_still_opens_when_the_text_moves_to_the_top() {
        let mut app = App::with_layout(
            "settings-top",
            r#"{"file_view": {"plug": "window.top"}, "breadcrumb": {"plug": "status_bar.left"}}"#,
        );
        app.command("settings.open");
        assert!(app.visible(NAME), "Ctrl+, phải mở trang cài đặt");
        assert!(app.visible("file_view"), "văn bản ở window.top vẫn hiện");
        app.draw(Vec::new());
        assert!(app.visible(NAME), "vẽ xong vẫn còn");
    }

    /// Trang cài đặt là hộp nổi, vẽ sau văn bản nên hiện được dù văn bản ở ổ nào.
    #[test]
    fn settings_opens_with_a_file_open_and_the_text_on_top() {
        let mut app = App::with_layout_file(
            "settings-top-file",
            "a.md",
            r#"{"file_view": {"plug": "window.top"}, "breadcrumb": {"plug": "status_bar.left"}}"#,
        );
        app.draw(Vec::new());
        app.command("settings.open");
        app.draw(Vec::new());
        assert!(app.visible(NAME));
        assert_eq!(app.gui.shell.center(), None, "văn bản ở ổ trên nên ổ giữa trống");
        let shown = app.draw(Vec::new());
        assert!(
            crate::testing::text_at(&shown, crate::i18n::t("settings.title")).is_some(),
            "tiêu đề trang cài đặt phải hiện trên màn hình"
        );
    }

    #[test]
    fn stored_history_is_deleted_only_on_the_second_click() {
        let mut app = App::with_config("clear-history");
        let state = app.dir.with_file_name("state");
        let store = crate::undo_history::engine::Histories::new(&state);
        app.gui.bench.borrow_mut().set_histories(Box::new(store), true);
        app.input(crate::window::domain::Input::Text("x".into()));
        app.press("ctrl+s");
        let records = || std::fs::read_dir(state.join("history")).map_or(0, Iterator::count);
        assert_eq!(records(), 1);
        app.command("settings.open");
        // Ẩn bảng phím tắt để nút nằm trong màn hình.
        app.gui.shell.module_mut::<SettingsPage>(NAME).unwrap().filter = "không có lệnh này".into();
        app.draw(Vec::new());
        let at = |app: &mut App, text: &str| crate::testing::text_at(&app.draw(Vec::new()), text).expect(text);
        let first = at(&mut app, t("settings.clear_history"));
        app.click(first + eframe::egui::vec2(3.0, 3.0));
        assert_eq!(records(), 1, "bấm một lần chưa xóa");
        let second = at(&mut app, t("settings.clear_history_confirm"));
        app.click(second + eframe::egui::vec2(3.0, 3.0));
        assert_eq!(records(), 0);
        assert!(app.message().contains('1'), "{}", app.message());
    }
}
