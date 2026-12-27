//! Điểm vào `rust-minimal-editor`: đọc tham số và cấu hình, lắp các module vào khung cửa sổ.

#![forbid(unsafe_code)]

mod breadcrumb;
mod brand;
mod code_action;
mod command_box;
mod document;
mod explorer;
mod file_view;
mod find;
mod folder_search;
mod git_status;
mod keymap;
mod language;
mod last_session;
mod i18n;
mod icons;
mod notice;
mod open_folder;
mod quick_open;
mod recent_folders;
mod replace;
mod save_as;
mod settings;
mod settings_button;
mod shared;
mod start_page;
mod sidebar;
mod switcher;
mod tab_bar;
mod terminal;
#[cfg(test)]
mod testing;
mod theme;
mod undo_history;
mod unsaved_dialog;
mod watch;
mod window;

use i18n::t;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui::{self, ViewportCommand};
use editor::Session;
use yisus_core_entity::{EntityId, Registry, Value};

use document::engine::FileStore;
use shared::Shared;
use watch::engine::FileWatcher;
use watch::{Reloader, Step};
use window::domain::Request;
use window::service::Shell;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_ID: &str = brand::ID;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Trước mọi lần đọc cấu hình. `--help` và `--version` không đụng tới file của người dùng.
    let moving = if args.iter().any(|arg| arg.starts_with('-')) { Vec::new() } else { settings::engine::move_old_dirs() };
    // Đọc ngôn ngữ trước, để cả `--help` cũng đúng ngôn ngữ.
    i18n::set(settings::engine::config_dir().as_deref().and_then(settings::engine::language).unwrap_or_else(i18n::system));
    let target = match args.as_slice() {
        [] => "",
        [flag] if flag == "-h" || flag == "--help" => {
            println!("{}", t("app.help"));
            return ExitCode::SUCCESS;
        }
        [flag] if flag == "-V" || flag == "--version" => {
            println!("{APP_ID} {VERSION}");
            return ExitCode::SUCCESS;
        }
        [path] if !path.starts_with('-') => path,
        _ => {
            eprintln!("{}", t("app.usage"));
            return ExitCode::from(2);
        }
    };
    // Không có tham số (mở từ panel, menu) thì làm tiếp phiên trước.
    let target = match (!target.is_empty()).then(|| std::path::absolute(target)) {
        Some(Ok(path)) => Some(path),
        Some(Err(error)) => {
            eprintln!("{APP_ID}: {error}");
            return ExitCode::from(1);
        }
        None => None,
    };
    match run(target.as_deref(), moving) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{APP_ID}: {error}");
            ExitCode::from(1)
        }
    }
}

/// Thư mục thì mở thư mục. File thì explorer lấy thư mục chứa nó làm gốc.
fn session(target: &Path) -> Session<FileStore> {
    if target.is_dir() {
        return Session::folder(FileStore, target.to_path_buf());
    }
    let root = target.parent().map_or_else(|| PathBuf::from("/"), Path::to_path_buf);
    Session::file(FileStore, root, target)
}

/// Phiên trước nếu có, không thì thư mục hiện tại.
/// File trong `library` (stub lấy ra từ thư viện của server) vẫn chỉ đọc như lúc nhảy tới nó.
fn restore(state_dir: Option<&Path>, library: Option<&Path>) -> Session<FileStore> {
    let Some(last) = state_dir.and_then(last_session::engine::load) else {
        return session(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));
    };
    let mut restored = Session::folder(FileStore, last.root);
    let active = last.active.filter(|file| last.files.contains(file));
    for file in last.files {
        let stub = library.is_some_and(|dir| file.starts_with(dir));
        restored.open_path(file.clone());
        if stub && restored.editor().path() == Some(file.as_path()) {
            restored.set_read_only(true);
        }
    }
    // Mở lại file đã có tab chỉ chuyển sang tab đó.
    if let Some(file) = active {
        restored.open_path(file);
    }
    restored
}

/// Logo của cửa sổ, thanh tác vụ và Alt+Tab. Dùng icon đã cài cho menu ứng dụng nếu có,
/// để giống panel; chưa cài thì dùng logo đi kèm.
fn logo(data_dir: Option<&Path>) -> egui::IconData {
    let installed = data_dir.and_then(|dir| std::fs::read(dir.join(format!("icons/hicolor/scalable/apps/{APP_ID}.svg"))).ok());
    installed.as_deref().and_then(picture).or_else(|| picture(include_bytes!("../logo.svg"))).unwrap_or_default()
}

fn picture(svg: &[u8]) -> Option<egui::IconData> {
    let hint = egui::SizeHint::Size { width: 256, height: 256, maintain_aspect_ratio: true };
    let image = egui_extras::image::load_svg_bytes_with_size(svg, hint, &Default::default()).ok()?;
    Some(egui::IconData {
        rgba: image.pixels.iter().flat_map(|pixel| pixel.to_srgba_unmultiplied()).collect(),
        width: image.size[0] as u32,
        height: image.size[1] as u32,
    })
}

/// Thư mục dữ liệu của người dùng theo XDG.
fn data_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
}

/// Cài đặt của các server đang cắm vào vùng soạn thảo.
fn server_settings(registry: &Registry) -> std::collections::BTreeMap<editor::Family, language::engine::Settings> {
    let mut out = std::collections::BTreeMap::new();
    for family in editor::Family::ALL {
        let context = [("language".to_string(), Value::Text(family.code().into()))].into_iter().collect();
        let related = registry.related(&EntityId::main(file_view::NAME), "language", &context).unwrap_or_default();
        let Some(values) = related.first().and_then(|relation| registry.resolved(&relation.entity).ok()) else {
            continue;
        };
        let command = match values.get("command") {
            Some(Value::Text(command)) => command.clone(),
            _ => String::new(),
        };
        let enabled = matches!(values.get("enabled"), Some(Value::Flag(true)));
        out.insert(family, language::engine::Settings { command, enabled });
    }
    out
}

/// `errors` là lỗi đã gặp trước khi có cửa sổ, được báo khi cửa sổ mở.
fn run(target: Option<&Path>, errors: Vec<String>) -> eframe::Result {
    let config_dir = settings::engine::config_dir();
    let state_dir = settings::engine::state_dir();
    let saved_recent = state_dir.as_deref().map(recent_folders::engine::load).unwrap_or_default();
    let session = match target {
        Some(target) => session(target),
        None => restore(state_dir.as_deref(), language::library::cache_dir().as_deref()),
    };
    let user_layout = config_dir.as_deref().map(settings::engine::layout_path);
    let (mut registry, mut layout_errors) = window::catalog::registry(user_layout.as_deref());
    layout_errors.splice(0..0, errors);
    // Bộ icon đang cắm vào `theme.icons`. Lỗi gói được báo chung với lỗi layout.
    if let Some(dir) = config_dir.as_deref().map(|dir| dir.join("extensions")) {
        layout_errors.extend(icons::engine::install(&mut registry, &dir));
    }
    icons::activate(icons::engine::from_registry(&registry));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_title(brand::NAME)
            .with_icon(logo(data_dir().as_deref()))
            .with_inner_size([1000.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        APP_ID,
        options,
        Box::new(|context| {
            let mut gui = Gui::new(session, registry, config_dir, state_dir, saved_recent);
            if !layout_errors.is_empty() {
                gui.bench.borrow_mut().report(layout_errors.join("; "));
            }
            if let Some(dir) = gui.state_dir.clone() {
                gui.load_histories(&dir);
            }
            gui.apply_theme(&context.egui_ctx);
            // Loader ảnh và SVG cho chế độ preview của tab.
            egui_extras::install_image_loaders(&context.egui_ctx);
            let ctx = context.egui_ctx.clone();
            gui.hub.borrow_mut().spawn = Some(language::engine::spawner(
                std::sync::Arc::new(move || ctx.request_repaint()),
                language::library::cache_dir(),
            ));
            let ctx = context.egui_ctx.clone();
            gui.hub.borrow_mut().load_names =
                Some(Box::new(move || language::builtins::load(std::sync::Arc::new(move || ctx.request_repaint()))));
            let ctx = context.egui_ctx.clone();
            match FileWatcher::new(move || ctx.request_repaint()) {
                Ok(watcher) => gui.reloader = Some(Reloader::new(Box::new(watcher))),
                Err(_) => gui.bench.borrow_mut().report("Không theo dõi được thay đổi của file."),
            }
            Ok(Box::new(gui))
        }),
    )
}

struct Gui {
    shell: Shell,
    bench: Shared,
    #[cfg_attr(not(test), allow(dead_code))]
    keymap: keymap::Keys,
    /// Font và cỡ chữ đang cài. Khác với cài đặt thì cài lại.
    applied: Option<(String, u8)>,
    title: String,
    /// `None` trong test, hoặc khi hệ điều hành không cho theo dõi file.
    reloader: Option<Reloader>,
    /// Nơi ghi phiên, và phiên đã ghi lần cuối.
    state_dir: Option<PathBuf>,
    saved_session: last_session::engine::Snapshot,
    hub: language::Shared,
}

impl Gui {
    fn new(
        session: Session<FileStore>,
        registry: Registry,
        config_dir: Option<PathBuf>,
        state_dir: Option<PathBuf>,
        saved_recent: Vec<PathBuf>,
    ) -> Self {
        let bench: Shared = Rc::new(RefCell::new(session));
        bench.borrow_mut().set_languages(window::catalog::language_table(&registry));
        theme::load(&registry);
        // Server đang cắm vào `file_view.language`, theo dimension của từng họ ngôn ngữ.
        let hub: language::Shared = Rc::new(RefCell::new(language::Hub::new(state_dir.clone(), server_settings(&registry))));
        hub.borrow_mut().languages.set_table(window::catalog::language_table(&registry));

        let mut keys = keymap::keymap_from(&registry);
        let mut values = settings::Settings::new(window::catalog::extensions());
        let mut errors = Vec::new();
        let mut old_side = None;
        if let Some(dir) = &config_dir {
            let (side, found) = settings::engine::load(dir, &mut values);
            old_side = side;
            errors.extend(found);
            errors.extend(keymap::engine::load(dir, &mut keys));
        }
        // Bên sidebar của bản trước chỉ còn tác dụng khi layout của người dùng chưa nói gì.
        let placed_by_user = config_dir.as_deref().map(settings::engine::layout_path).is_some_and(|path| {
            matches!(window::layout::read_user_file(&path), Ok(Some((entries, _))) if entries.iter().any(|e| e.module == "sidebar"))
        });
        if !errors.is_empty() {
            bench.borrow_mut().report(errors.join("; "));
        }
        let changes = values.changes();
        let values = Rc::new(RefCell::new(values));
        let keys = keymap::KeyState::new(keys, config_dir.clone(), Rc::clone(&bench));

        let mut shell = Shell::new(registry, vec![file_view::NAME.into()]);
        shell.bind(Box::new(keymap::KeyBindings(Rc::clone(&keys))));
        shell.install("sidebar", Box::new(sidebar::Sidebar));
        shell.install("switcher", Box::new(switcher::Switcher::default()));
        shell.install("settings_button", Box::new(settings_button::SettingsButton));
        shell.install(explorer::NAME, Box::new(explorer::ExplorerPanel::new(Rc::clone(&bench), Rc::clone(&hub))));
        shell.install(folder_search::NAME, Box::new(folder_search::FolderSearch::new(Rc::clone(&bench))));
        shell.install("command_box", Box::new(command_box::CommandBox));
        shell.install(find::NAME, Box::new(find::Find::new(Rc::clone(&bench))));
        shell.install(replace::NAME, Box::new(replace::Replace::new(Rc::clone(&bench))));
        shell.install(quick_open::NAME, Box::new(quick_open::QuickOpen::new(Rc::clone(&bench))));
        shell.install(open_folder::NAME, Box::new(open_folder::OpenFolder::new(Rc::clone(&bench))));
        shell.install(save_as::NAME, Box::new(save_as::SaveAs::new(Rc::clone(&bench))));
        let recent = recent_folders::RecentFolders::new(Rc::clone(&bench), state_dir.clone(), saved_recent);
        shell.install(recent_folders::NAME, Box::new(recent));
        shell.install("status_bar", Box::new(window::status::StatusBar));
        shell.install("breadcrumb", Box::new(breadcrumb::Breadcrumb::new(Rc::clone(&bench))));
        shell.install("notice", Box::new(window::status::Notice { bench: Rc::clone(&bench) }));
        shell.install("cursor_info", Box::new(window::status::CursorInfo { bench: Rc::clone(&bench) }));
        shell.install(file_view::NAME, Box::new(file_view::FileView::new(Rc::clone(&bench), Rc::clone(&hub))));
        shell.install(code_action::NAME, Box::new(code_action::CodeActions::new(Rc::clone(&bench), Rc::clone(&hub))));
        shell.install(language::NAME, Box::new(language::LanguageStatus::new(Rc::clone(&bench), Rc::clone(&hub))));
        let page = settings::SettingsPage::new(Rc::clone(&bench), values, Rc::clone(&keys), config_dir);
        shell.install(settings::NAME, Box::new(page));
        shell.install(tab_bar::NAME, Box::new(tab_bar::TabBar { bench: Rc::clone(&bench) }));
        let dialog = unsaved_dialog::UnsavedDialog { bench: Rc::clone(&bench) };
        shell.install(unsaved_dialog::NAME, Box::new(dialog));
        shell.install(terminal::NAME, Box::new(terminal::Terminal::new(Rc::clone(&bench))));
        shell.install(theme::NAME, Box::new(theme::Theme::default()));
        for changed in changes {
            shell.push(Request::Configure { name: changed.module, key: changed.key, value: changed.value });
        }
        if old_side.as_deref() == Some("right") && !placed_by_user {
            shell.set_place("sidebar", window::service::WINDOW, "right");
        }
        shell.focus = file_view::NAME.into();
        // Mở thư mục thì cây thư mục hiện sẵn và nhận phím.
        if bench.borrow_mut().take_show_explorer() {
            shell.push(Request::Show(explorer::NAME.into()));
        }
        let saved_session = Default::default();
        Self { shell, bench, keymap: keys, applied: None, title: String::new(), reloader: None, state_dir, saved_session, hub }
    }

    /// Cài font khi cài đặt đổi.
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let values = self.shell.values(theme::NAME);
        let family = match values.get("font_family") {
            Some(Value::Text(family)) => family.clone(),
            _ => String::new(),
        };
        let size = match values.get("font_size") {
            Some(Value::Number(size)) => u8::try_from(*size).unwrap_or(15),
            _ => 15,
        };
        let wanted = Some((family, size));
        if wanted != self.applied {
            if let Some((family, size)) = &wanted {
                theme::install(ctx, family, *size);
            }
            self.applied = wanted;
        }
    }

    /// Nút đóng cửa sổ và font. Chạy trước khi vẽ.
    fn before_draw(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.bench.borrow().should_quit() {
            self.bench.borrow_mut().request_quit();
            if !self.bench.borrow().should_quit() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            self.follow_up();
        }
        self.apply_theme(ctx);
    }

    /// Đọc lại file bị sửa từ ngoài.
    fn sync_files(&mut self, ctx: &egui::Context) {
        let Some(reloader) = &mut self.reloader else {
            return;
        };
        match reloader.step(&self.bench, Instant::now()) {
            Step::Wait(left) => ctx.request_repaint_after(left),
            Step::Reloaded => ctx.request_repaint(),
            Step::Idle => {}
        }
    }

    /// Một công tắc của vùng văn bản, mặc định bật.
    fn preference(&self, key: &str) -> bool {
        !matches!(self.shell.values(file_view::NAME).get(key), Some(Value::Flag(false)))
    }

    /// Lấy lại lịch sử hoàn tác của các tab vừa mở, và dọn lịch sử cũ ở luồng riêng.
    fn load_histories(&mut self, state_dir: &Path) {
        let on = self.preference("keep_history");
        self.bench.borrow_mut().set_histories(Box::new(undo_history::engine::Histories::new(state_dir)), on);
        let histories = undo_history::engine::Histories::new(state_dir);
        std::thread::spawn(move || histories.prune(std::time::SystemTime::now()));
    }

    /// Tự động lưu. Cửa sổ mất focus thì lưu ngay. Bộ gõ đang soạn dở thì chờ.
    fn auto_save(&mut self, now: Instant, focused: bool) -> Option<std::time::Duration> {
        let on = self.preference("auto_save");
        self.bench.borrow_mut().set_auto_save(on);
        self.bench.borrow_mut().set_keep_history(self.preference("keep_history"));
        if !window::handler::Sink::preedit_mut(&mut self.shell).is_empty() {
            return on.then_some(editor::AUTO_SAVE_DELAY);
        }
        self.bench.borrow_mut().step_auto_save(now, !focused)
    }

    /// Tiêu đề và việc đóng cửa sổ. Chạy sau khi vẽ.
    fn after_draw(&mut self, ctx: &egui::Context) {
        self.remember_session();
        if let Some(title) = self.shell.window_title()
            && title != self.title
        {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if self.bench.borrow().should_quit() && !ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Chạy server, gửi văn bản và nhận lỗi, bản sửa.
    fn sync_languages(&mut self, ctx: &egui::Context) {
        let wait = self.hub.borrow_mut().step(&mut self.bench.borrow_mut(), Instant::now());
        if let Some(wait) = wait {
            ctx.request_repaint_after(wait);
        }
        self.follow_up();
    }

    /// Ghi phiên khi thư mục, các tab hoặc tab đang chọn đổi. Ghi ngay nên app bị tắt đột ngột vẫn giữ.
    fn remember_session(&mut self) {
        let Some(dir) = &self.state_dir else {
            return;
        };
        let bench = self.bench.borrow();
        let now = last_session::engine::Snapshot {
            root: bench.root().to_path_buf(),
            active: bench.editor().path().map(Path::to_path_buf),
            files: bench.open_files(),
        };
        drop(bench);
        if now != self.saved_session {
            if let Err(error) = last_session::engine::save(dir, &now) {
                eprintln!("{APP_ID}: session.txt: {error}");
            }
            self.saved_session = now;
        }
    }

    fn follow_up(&mut self) {
        for request in shared::follow_up(&self.bench) {
            self.shell.push(request);
        }
    }

    /// Đọc phím rồi làm những việc khung để lại cho app. Chạy trước khi vẽ.
    fn keys(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        window::handler::handle(events, &mut self.shell);
        for request in std::mem::take(&mut self.shell.outbox) {
            match request {
                Request::Run(name) => self.shell.run_named(name),
                Request::Copy(text) => ctx.copy_text(text),
                Request::Quit => self.shell.run_named_quit(),
                _ => {}
            }
        }
    }
}

impl eframe::App for Gui {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.keys(&ctx);
        self.before_draw(&ctx);
        let working = self.shell.tick();
        let changed = self.shell.draw(ui);
        // Sau khi vẽ, để tab vừa mở trong khung hình này được theo dõi ngay.
        self.sync_files(&ctx);
        self.sync_languages(&ctx);
        if let Some(wait) = self.auto_save(Instant::now(), ctx.input(|i| i.focused)) {
            ctx.request_repaint_after(wait);
        }
        self.after_draw(&ctx);
        if changed || working || !self.shell.outbox.is_empty() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_tabs_come_back_and_the_chosen_one_stays_chosen() {
        let dir = std::env::temp_dir().join(format!("yisus-restore-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let (a, b) = (dir.join("work/a.md"), dir.join("work/b.md"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let snapshot = last_session::engine::Snapshot {
            root: dir.join("work"),
            active: Some(a.clone()),
            files: vec![a.clone(), b.clone(), dir.join("work/gone.md")],
        };
        last_session::engine::save(&dir, &snapshot).unwrap();
        let restored = restore(Some(&dir), None);
        assert_eq!(restored.root(), dir.join("work"));
        assert_eq!(restored.open_files(), [a.clone(), b]);
        assert_eq!(restored.tabs().len(), 2, "không còn tab trống");
        assert_eq!(restored.editor().path(), Some(a.as_path()));
    }

    #[test]
    fn every_default_shortcut_can_be_typed_on_a_keyboard() {
        use crate::keymap::KeyChord;
        for spec in keymap::COMMANDS {
            for keys in spec.keys.split_whitespace() {
                let want = KeyChord::parse(keys).unwrap();
                let modifiers = Modifiers { ctrl: want.ctrl, alt: want.alt, shift: want.shift, ..Default::default() };
                let typed = Key::ALL.iter().filter_map(|key| window::handler::chord_of(*key, modifiers));
                assert!(typed.into_iter().any(|chord| chord.key == want.key), "{}: {keys}", spec.name);
            }
        }
    }

    #[test]
    fn arrow_keys_with_alt_and_shift_add_cursors() {
        let held = Modifiers { alt: true, shift: true, ..Default::default() };
        let gui = run_events(vec![
            Event::Paste("a\nb".into()),
            key(Key::ArrowUp, held),
            key(Key::X, Modifiers::NONE),
            Event::Text("x".into()),
        ]);
        assert_eq!(gui.bench.borrow().editor().document().to_text(), "ax\nbx");
    }

    #[test]
    fn auto_save_waits_for_a_pause_and_saves_at_once_when_the_window_or_tab_is_left() {
        let mut app = testing::App::file("auto-save", "a.md");
        let on_disk = |app: &testing::App, name: &str| std::fs::read_to_string(app.dir.join(name)).unwrap();
        let start = Instant::now();
        assert_eq!(app.gui.auto_save(start, true), None, "chưa sửa gì");
        app.input(window::domain::Input::Text("x".into()));
        assert!(app.gui.auto_save(start, true).is_some());
        app.input(window::domain::Input::Text("y".into()));
        // Gõ tiếp thì đếm lại từ đầu.
        app.gui.auto_save(start + editor::AUTO_SAVE_DELAY, true);
        assert_eq!(on_disk(&app, "a.md"), "alpha\n");
        app.gui.auto_save(start + editor::AUTO_SAVE_DELAY * 2, true);
        assert_eq!(on_disk(&app, "a.md"), "xyalpha\n");
        assert_eq!(app.message(), "", "lưu được thì im lặng");
        app.input(window::domain::Input::Text("z".into()));
        *app.gui.shell.preedit_mut() = "ê".into();
        app.gui.auto_save(start, false);
        assert_eq!(on_disk(&app, "a.md"), "xyalpha\n", "bộ gõ đang soạn dở");
        app.gui.shell.preedit_mut().clear();
        app.gui.auto_save(start, false);
        assert_eq!(on_disk(&app, "a.md"), "xyzalpha\n");
        app.input(window::domain::Input::Text("t".into()));
        app.open("b.md");
        assert_eq!(on_disk(&app, "a.md"), "xyztalpha\n", "đổi tab thì lưu");
        app.input(window::domain::Input::Text("w".into()));
        app.press("ctrl+w");
        assert_eq!(on_disk(&app, "b.md"), "wbeta\n", "đóng tab thì lưu, không hỏi");
        assert!(!app.gui.bench.borrow().modal());
    }

    /// Đo một lần tự lưu: cargo test --release auto_save_cost -- --ignored --nocapture
    #[test]
    #[ignore = "đo hiệu năng, chỉ có nghĩa với bản release"]
    fn auto_save_cost() {
        // Trong target/ để đo ổ đĩa thật, không phải /tmp trong RAM.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/auto-save");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, size) in [("10 KB", 10_000), ("1 MB", 1_000_000)] {
            let file = dir.join("big.txt");
            std::fs::write(&file, "một dòng chữ\n".repeat(size / 17)).unwrap();
            let mut session = Session::file(FileStore, dir.clone(), &file);
            session.set_auto_save(true);
            session.set_histories(Box::new(undo_history::engine::Histories::new(&dir)), true);
            // Trường hợp nặng nhất: lịch sử đầy 1 MB.
            session.text_mut().insert_paste(&"dán ".repeat(size / 12));
            let mut times: Vec<f64> = (0..30)
                .map(|_| {
                    session.text_mut().insert_char('x');
                    let start = Instant::now();
                    session.step_auto_save(start, true);
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!("{name}: giữa {:.1} ms, lớn nhất {:.1} ms", times[15], times[29]);
        }
    }

    #[test]
    fn a_large_file_is_auto_saved_in_the_background_while_typing_goes_on() {
        use window::domain::Input;
        let mut app = testing::App::file("auto-save-large", "a.md");
        let file = app.dir.join("a.md");
        let disk = || std::fs::read_to_string(&file).unwrap();
        let settle = |app: &mut testing::App| {
            let start = Instant::now();
            while app.gui.bench.borrow().editor().is_saving() {
                assert!(start.elapsed().as_secs() < 10);
                app.gui.auto_save(start, true);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        let big = "dòng chữ\n".repeat(60_000);
        app.input(Input::Paste(big.clone()));
        let start = Instant::now();
        app.gui.auto_save(start, true);
        let wait = app.gui.auto_save(start + editor::AUTO_SAVE_DELAY, true);
        assert!(app.gui.bench.borrow().editor().is_saving());
        assert!(wait.is_some_and(|wait| wait < editor::AUTO_SAVE_DELAY), "phải hỏi lại sớm");
        // Gõ tiếp khi đang ghi: chữ mới vẫn là chưa lưu.
        app.input(Input::Text("mới".into()));
        settle(&mut app);
        assert_eq!(disk(), format!("{big}alpha\n"));
        assert!(app.gui.bench.borrow().editor().document().is_modified());
        app.press("ctrl+z");
        assert!(!app.gui.bench.borrow().editor().document().is_modified(), "hoàn tác về đúng bản trên đĩa");
        app.press("ctrl+y");
        // Rời cửa sổ hay Ctrl+S trong lúc đang ghi: chờ xong rồi ghi bản mới nhất, không tự báo xung đột.
        app.gui.auto_save(start, true);
        app.gui.auto_save(start + editor::AUTO_SAVE_DELAY, true);
        app.input(Input::Text("!".into()));
        app.gui.auto_save(start, false);
        assert_eq!(disk(), format!("{big}mới!alpha\n"));
        app.input(Input::Text("?".into()));
        app.gui.auto_save(start, true);
        app.gui.auto_save(start + editor::AUTO_SAVE_DELAY, true);
        app.press("ctrl+s");
        assert_eq!(disk(), format!("{big}mới!?alpha\n"));
        assert!(matches!(app.gui.bench.borrow().notice(), Some(editor::Notice::Saved { .. })), "{}", app.message());
        // File bị đổi từ ngoài: không ghi đè.
        app.input(Input::Text("x".into()));
        std::fs::write(&file, "ngoài\n").unwrap();
        app.gui.auto_save(start, true);
        app.gui.auto_save(start + editor::AUTO_SAVE_DELAY, true);
        settle(&mut app);
        assert_eq!(disk(), "ngoài\n");
        assert!(app.message().contains("a.md"), "{}", app.message());
    }

    #[test]
    fn auto_save_never_overwrites_an_outside_change_and_can_be_turned_off() {
        let mut app = testing::App::with_config("auto-save-stop");
        let file = app.dir.join("a.md");
        let now = Instant::now();
        app.input(window::domain::Input::Text("x".into()));
        std::fs::write(&file, "người khác sửa\n").unwrap();
        app.gui.auto_save(now, false);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "người khác sửa\n");
        assert!(app.message().contains("a.md"), "{}", app.message());
        app.input(window::domain::Input::Text("y".into()));
        app.gui.auto_save(now, false);
        assert_eq!(app.message(), "", "chỉ báo một lần");
        // Tự bấm Ctrl+S hai lần để ghi đè, sau đó tự lưu chạy lại.
        app.press("ctrl+s");
        app.press("ctrl+s");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "xyalpha\n");
        app.gui.auto_save(now, true);
        app.input(window::domain::Input::Text("z".into()));
        app.gui.auto_save(now, false);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "xyzalpha\n");
        app.set("preferences.auto_save", "false");
        app.draw(Vec::new());
        app.input(window::domain::Input::Text("t".into()));
        app.gui.auto_save(now, false);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "xyzalpha\n");
    }

    #[test]
    fn undo_still_works_after_the_app_is_closed_and_opened_again() {
        let dir = std::env::temp_dir().join(format!("yisus-undo-{}", std::process::id()));
        let state = dir.join("state");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "đầu\n").unwrap();
        let _ = std::fs::remove_dir_all(state.join("history"));
        let open = |file: &Path| {
            let (registry, _) = window::catalog::registry(None);
            let mut gui = Gui::new(session(file), registry, None, Some(state.clone()), Vec::new());
            gui.load_histories(&state);
            gui
        };
        let records = || std::fs::read_dir(state.join("history")).map_or(0, Iterator::count);
        let mut gui = open(&file);
        gui.auto_save(Instant::now(), true);
        assert_eq!(records(), 0, "chưa sửa thì không cất gì");
        window::handler::handle(vec![Event::Paste("x\ny".into())], &mut gui.shell);
        gui.auto_save(Instant::now(), false);
        drop(gui);
        assert_eq!((std::fs::read_to_string(&file).unwrap().as_str(), records()), ("x\nyđầu\n", 1));

        let mut gui = open(&file);
        gui.shell.run_named("edit.undo");
        assert_eq!(gui.bench.borrow().editor().document().to_text(), "đầu\n");
        gui.auto_save(Instant::now(), false);
        drop(gui);
        let mut gui = open(&file);
        gui.shell.run_named("edit.redo");
        assert_eq!(gui.bench.borrow().editor().document().to_text(), "x\nyđầu\n", "làm lại cũng còn sau khi mở lại");
        gui.auto_save(Instant::now(), false);
        gui.bench.borrow_mut().clear_histories();
        assert_eq!(records(), 0);
        drop(gui);

        // File bị sửa ở nơi khác: lịch sử cũ không được dùng.
        let mut gui = open(&file);
        window::handler::handle(vec![Event::Paste("z".into())], &mut gui.shell);
        gui.auto_save(Instant::now(), false);
        drop(gui);
        std::fs::write(&file, "hoàn toàn khác\n").unwrap();
        let mut gui = open(&file);
        gui.shell.run_named("edit.undo");
        assert_eq!(gui.bench.borrow().editor().document().to_text(), "hoàn toàn khác\n");
        drop(gui);

        // File hay chứa bí mật: không cất.
        let secret = dir.join(".env.local");
        std::fs::write(&secret, "").unwrap();
        let before = records();
        let mut gui = open(&secret);
        window::handler::handle(vec![Event::Paste("KEY=1".into())], &mut gui.shell);
        gui.auto_save(Instant::now(), false);
        assert_eq!(std::fs::read_to_string(&secret).unwrap(), "KEY=1");
        assert_eq!(records(), before);
    }

    #[test]
    fn a_library_stub_comes_back_read_only() {
        let dir = std::env::temp_dir().join(format!("yisus-restore-stub-{}", std::process::id()));
        let (work, library) = (dir.join("work"), dir.join("library"));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&library).unwrap();
        let (own, stub) = (work.join("a.php"), library.join("stub.php"));
        std::fs::write(&own, "a").unwrap();
        std::fs::write(&stub, "b").unwrap();
        let snapshot = last_session::engine::Snapshot { root: work, active: None, files: vec![own, stub] };
        last_session::engine::save(&dir, &snapshot).unwrap();
        let restored = restore(Some(&dir), Some(&library));
        let read_only: Vec<bool> = restored.tabs().iter().map(|tab| tab.editor().document().is_read_only()).collect();
        assert_eq!(read_only, [false, true]);
    }

    #[test]
    fn the_logo_is_a_full_picture() {
        let logo = logo(None);
        assert_eq!((logo.width, logo.height, logo.rgba.len()), (256, 256, 256 * 256 * 4));
        assert!(logo.rgba.chunks(4).any(|pixel| pixel == [0x4c, 0x9a, 0xff, 0xff]));
    }
    use eframe::egui::{Event, ImeEvent, Key, Modifiers};
    use window::handler::Sink;

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    /// Chạy các sự kiện trên buffer trống, qua đúng đường phím của app.
    fn run_events(events: Vec<Event>) -> Gui {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
        let bench = Session::folder(FileStore, root);
        let mut gui = Gui::new(bench, window::catalog::registry(None).0, None, None, Vec::new());
        // Bắt đầu với sidebar đóng, phím ở văn bản.
        gui.shell.run_named("view.explorer");
        // Chỗ trống không nhận chữ: các test gõ phải có tab Untitled trước.
        gui.shell.run_named("file.untitled");
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput { events, ..Default::default() });
        gui.keys(&ctx);
        let _ = ctx.end_pass();
        gui
    }

    fn text(gui: &Gui) -> String {
        gui.bench.borrow().editor().document().to_text()
    }

    #[test]
    fn ctrl_slash_uses_the_comment_of_the_language_from_the_catalog() {
        let mut app = testing::App::folder("lang-css");
        std::fs::write(app.dir.join("a.css"), "body").unwrap();
        std::fs::write(app.dir.join("b.json"), "{}").unwrap();
        app.open("a.css");
        app.command("edit.toggleComment");
        assert_eq!(app.text(), "/*body*/", "CSS bọc bằng khối");
        app.open("b.json");
        app.command("edit.toggleComment");
        assert_eq!(app.text(), "{}", "JSON không có bình luận nên không đổi");
    }

    #[test]
    fn alt_1_toggles_without_typing_the_digit() {
        let gui = run_events(vec![key(Key::Num1, Modifiers::ALT), Event::Text("1".into())]);
        assert!(gui.shell.visible("explorer"));
        assert_eq!(text(&gui), "");
        let gui = run_events(vec![key(Key::Num1, Modifiers::NONE), Event::Text("1".into())]);
        assert_eq!(text(&gui), "1");
    }

    #[test]
    fn composition_stays_out_of_the_document_until_commit() {
        let compose = Event::Ime(ImeEvent::Preedit { text: "việ".into(), active_range_chars: None });
        let mut gui = run_events(vec![compose.clone(), key(Key::Backspace, Modifiers::NONE)]);
        assert_eq!((text(&gui).as_str(), gui.shell.preedit_mut().as_str()), ("", "việ"));
        let mut gui = run_events(vec![compose, Event::Ime(ImeEvent::Commit("việt".into()))]);
        assert_eq!((text(&gui).as_str(), gui.shell.preedit_mut().as_str()), ("việt", ""));
    }

    #[test]
    fn the_old_sidebar_setting_still_moves_the_panel_to_the_right() {
        let mut app = testing::App::with_settings_file("side", "[appearance]\nsidebar = \"right\"\n");
        app.draw(Vec::new());
        let output = app.draw(Vec::new());
        assert!(testing::text_at(&output, "EXPLORER").unwrap().x > 500.0);
        assert!(app.gui.bench.borrow().notice().is_none(), "không báo là khóa lạ");
    }

    #[test]
    fn unreadable_argument_falls_back_to_its_folder() {
        let dir = std::env::temp_dir().join(format!("yisus-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bin"), [0xff, 0xfe]).unwrap();
        let mut opened = session(&dir.join("bin"));
        let failed = matches!(opened.notice(), Some(editor::Notice::OpenFailed { error: editor::EditorError::NotUtf8, .. }));
        assert!(failed);
        assert!(opened.take_show_explorer());
        assert_eq!(opened.file_name(), None);
    }

    #[test]
    fn quit_key_reaches_the_app() {
        let gui = run_events(vec![key(Key::Q, Modifiers::CTRL)]);
        assert!(gui.bench.borrow().should_quit());
    }
}
