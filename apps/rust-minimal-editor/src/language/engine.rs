//! Chạy server thành tiến trình con, nhớ thư mục đã tin, và `Hub` nối chúng với phiên làm việc.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use editor::{Diagnostic, DocumentStore, Event, Family, LanguageServer, Languages, Names, Outcome, Pos, Session, inside};
use serde_json::{Value, json};

use super::domain::{Client, Frames, frame};
use super::library::Library;
use crate::document::engine::FileStore;
use crate::i18n::{t, tf};

const TRUSTED: &str = "trusted.txt";

/// Gọi khi server gửi gì đó, để giao diện vẽ lại.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Cái gì cần để chạy một server.
pub struct Start<'a> {
    pub family: Family,
    pub root: &'a Path,
    /// `Cargo.toml` của các file Rust đang mở.
    pub manifests: &'a BTreeSet<PathBuf>,
    /// Lệnh người dùng đặt; rỗng là tự tìm.
    pub command: &'a str,
}

pub type Spawn = Box<dyn Fn(&Start) -> Result<Box<dyn LanguageServer>, String>>;

struct Process {
    child: Child,
    input: Sender<Vec<u8>>,
    output: Receiver<Result<Value, String>>,
    client: Client,
    root: PathBuf,
    dead: bool,
}

impl Process {
    fn flush(&mut self) {
        for message in self.client.out.drain(..) {
            let _ = self.input.send(frame(&message));
        }
    }
}

impl LanguageServer for Process {
    fn open(&mut self, path: &Path, text: &str) {
        self.client.open(path, text);
        self.flush();
    }
    fn change(&mut self, path: &Path, text: &str) {
        self.client.change(path, text);
        self.flush();
    }
    fn save(&mut self, path: &Path) {
        self.client.save(path);
        self.flush();
    }
    fn close(&mut self, path: &Path) {
        self.client.close(path);
        self.flush();
    }
    fn actions(&mut self, path: &Path, at: Pos, diagnostics: &[Diagnostic]) {
        self.client.actions(path, at, diagnostics);
        self.flush();
    }
    fn define(&mut self, path: &Path, at: Pos) {
        self.client.define(path, at);
        self.flush();
    }
    fn complete(&mut self, path: &Path, at: Pos, sign: Option<char>) {
        self.client.complete(path, at, sign);
        self.flush();
    }
    fn resolve_completion(&mut self, path: &Path, id: u64) {
        self.client.resolve_completion(path, id);
        self.flush();
    }
    fn triggers(&self) -> &[char] {
        &self.client.triggers
    }
    fn run(&mut self, id: u64) {
        self.client.run(id);
        self.flush();
    }
    fn poll(&mut self) -> Vec<Event> {
        let mut stopped = None;
        while let Ok(message) = self.output.try_recv() {
            match message {
                Ok(message) => self.client.receive(message),
                Err(error) => stopped = Some(error),
            }
        }
        self.flush();
        let mut events = self.client.events();
        // Symlink trong thư mục có thể trỏ ra ngoài: xét đích thật trước khi cho sửa.
        for event in &mut events {
            if let Event::Edit(files) = event
                && !files.iter().all(|file| really_inside(&self.root, &file.path))
            {
                *event = Event::Refused;
            }
        }
        if let Some(reason) = stopped
            && !std::mem::replace(&mut self.dead, true)
        {
            events.push(Event::Stopped(reason));
        }
        events
    }
}

fn really_inside(root: &Path, path: &Path) -> bool {
    match (std::fs::canonicalize(root), std::fs::canonicalize(path)) {
        (Ok(root), Ok(path)) => inside(&root, &path),
        _ => false,
    }
}

impl Drop for Process {
    /// Xin thoát tử tế, quá nửa giây thì tắt.
    fn drop(&mut self) {
        let _ = self.input.send(frame(&json!({"jsonrpc": "2.0", "id": 0, "method": "shutdown"})));
        let _ = self.input.send(frame(&json!({"jsonrpc": "2.0", "method": "exit"})));
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Thư mục hay chứa server và runtime của chúng. App mở từ panel không có PATH của shell.
pub(super) fn search_path() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return dirs;
    };
    for dir in [".local/share/nvim/mason/bin", ".cargo/bin", ".local/bin", ".config/herd-lite/bin"] {
        dirs.push(home.join(dir));
    }
    let mut nodes: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(home.join(".config/nvm/versions/node"))
        .into_iter()
        .chain(std::fs::read_dir(home.join(".nvm/versions/node")))
        .flatten()
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let version = name.trim_start_matches('v').split('.').filter_map(|part| part.parse().ok()).collect();
            (version, entry.path().join("bin"))
        })
        .collect();
    nodes.sort();
    dirs.extend(nodes.pop().map(|(_, dir)| dir));
    dirs
}

/// Server của mỗi họ ngôn ngữ, chạy thật. `cache` giữ các file lấy ra từ thư viện của server.
pub fn spawner(wake: Wake, cache: Option<PathBuf>) -> Spawn {
    Box::new(move |start: &Start| {
        let (name, args): (&str, &[&str]) = match start.family {
            Family::Rust => ("rust-analyzer", &[]),
            Family::TypeScript => ("vtsls", &["--stdio"]),
            Family::Php => ("phpactor", &["language-server"]),
        };
        let wanted = if start.command.is_empty() { name } else { start.command };
        let dirs = search_path();
        let program = if wanted.contains('/') {
            Some(PathBuf::from(wanted))
        } else {
            dirs.iter().map(|dir| dir.join(wanted)).find(|file| file.is_file())
        };
        let program = program.ok_or_else(|| tf("language.not_found", &[wanted]))?;
        let path: OsString = std::env::join_paths(&dirs).map_err(|error| error.to_string())?;
        let options = match start.family {
            Family::Rust if !start.manifests.is_empty() => {
                json!({"linkedProjects": start.manifests.iter().collect::<Vec<_>>()})
            }
            _ => Value::Null,
        };
        let mut child = Command::new(&program)
            .args(args)
            .current_dir(start.root)
            .env("PATH", &path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("{}: {error}", program.display()))?;
        let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("pipe".into());
        };
        let (input, outgoing) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for bytes in outgoing {
                if stdin.write_all(&bytes).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        let (incoming, output) = channel();
        let wake = Arc::clone(&wake);
        let library = cache.clone().filter(|_| start.family == Family::Php).map(|dir| Library { dir, path });
        std::thread::spawn(move || {
            let mut frames = Frames::default();
            let mut buffer = [0u8; 16 * 1024];
            let reason = loop {
                let read = match stdout.read(&mut buffer) {
                    Ok(0) => break t("language.exited").to_string(),
                    Ok(read) => read,
                    Err(error) => break error.to_string(),
                };
                match frames.push(&buffer[..read]) {
                    Ok(messages) => {
                        for mut message in messages {
                            if let Some(library) = &library {
                                library.localize(&mut message);
                            }
                            let _ = incoming.send(Ok(message));
                            wake();
                        }
                    }
                    Err(error) => break error,
                }
            };
            let _ = incoming.send(Err(reason));
            wake();
        });
        let read = |path: &Path| std::fs::read_to_string(path).ok();
        let mut process = Process {
            child,
            input,
            output,
            client: Client::new(start.root, options, read),
            root: start.root.to_path_buf(),
            dead: false,
        };
        process.flush();
        Ok(Box::new(process) as Box<dyn LanguageServer>)
    })
}

/// Cài đặt của một server, đọc từ registry.
#[derive(Clone, Default)]
pub struct Settings {
    pub command: String,
    pub enabled: bool,
}

pub type LoadNames = Box<dyn FnOnce() -> Receiver<Names>>;

pub type Shared = Rc<RefCell<Hub>>;

/// Trạng thái ngôn ngữ mà `file_view`, `code_action` và mục trạng thái dùng chung.
#[derive(Default)]
pub struct Hub {
    pub languages: Languages,
    trusted: BTreeSet<PathBuf>,
    state_dir: Option<PathBuf>,
    pub settings: BTreeMap<Family, Settings>,
    /// Server đã hỏng ở thư mục này; không tự chạy lại.
    failed: BTreeSet<Family>,
    root: PathBuf,
    manifests: BTreeSet<PathBuf>,
    /// Con trỏ chữ trên màn hình, để menu gợi ý hiện cạnh nó.
    pub cursor: Option<eframe::egui::Rect>,
    /// `None` trong test chưa cần server.
    pub spawn: Option<Spawn>,
    /// Cách hỏi tên có sẵn của PHP. Dùng một lần, khi mở file PHP đầu tiên. `None` trong test.
    pub load_names: Option<LoadNames>,
    names: Option<Receiver<Names>>,
}

impl Hub {
    pub fn new(state_dir: Option<PathBuf>, settings: BTreeMap<Family, Settings>) -> Self {
        let trusted = state_dir
            .as_ref()
            .and_then(|dir| std::fs::read_to_string(dir.join(TRUSTED)).ok())
            .map(|text| text.lines().filter(|line| !line.is_empty()).map(PathBuf::from).collect())
            .unwrap_or_default();
        Self { trusted, state_dir, settings, ..Self::default() }
    }

    pub fn trusts(&self, root: &Path) -> bool {
        self.trusted.contains(root)
    }

    /// Server của họ này đã hỏng và đang không chạy.
    pub fn has_failed(&self, family: Family) -> bool {
        self.failed.contains(&family)
    }

    /// Cho server đã hỏng chạy lại ở lượt sau.
    pub fn retry(&mut self, family: Family) {
        self.failed.remove(&family);
    }

    /// Tin hoặc thôi tin đúng thư mục này. Ghi hỏng thì trả lỗi.
    pub fn set_trust(&mut self, root: &Path, on: bool) -> Result<(), String> {
        if on {
            self.trusted.insert(root.to_path_buf());
            self.failed.clear();
        } else {
            self.trusted.remove(root);
        }
        let Some(dir) = &self.state_dir else {
            return Ok(());
        };
        let text: String = self
            .trusted
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .filter(|path| !path.contains('\n'))
            .map(|path| path + "\n")
            .collect();
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        FileStore.write(&dir.join(TRUSTED), text.as_bytes()).map(|_| ()).map_err(|error| format!("{error:?}"))
    }

    /// Một lượt: chạy hoặc dừng server theo tab đang mở, gửi văn bản, nhận lỗi và bản sửa.
    /// Trả thời gian cần gọi lại.
    pub fn step(&mut self, bench: &mut Session<FileStore>, now: Instant) -> Option<Duration> {
        if self.root != bench.root() {
            self.languages.stop_all();
            self.failed.clear();
            self.root = bench.root().to_path_buf();
        }
        // Tên có sẵn không cần server, nên có cả khi thư mục chưa được tin.
        if self.load_names.is_some()
            && bench.documents().iter().any(|(path, _)| self.languages.family_of(path) == Some(Family::Php))
        {
            self.names = self.load_names.take().map(|load| load());
        }
        if let Some(names) = self.names.as_ref().and_then(|receiver| receiver.try_recv().ok()) {
            self.languages.names = names;
            self.names = None;
        }
        if !self.trusted.contains(&self.root) {
            self.languages.stop_all();
            return None;
        }
        self.start(bench);
        let wait = self.languages.sync(&bench.documents(), now);
        for outcome in self.languages.poll(&self.root, &bench.documents()) {
            match outcome {
                Outcome::Apply(files) => {
                    if !bench.apply_file_edits(&files) {
                        bench.report(t("language.refused"));
                    }
                }
                Outcome::Refused => bench.report(t("language.refused")),
                Outcome::Jump(targets) => match targets.split_first() {
                    None => bench.report(t("language.no_definition")),
                    Some((first, rest)) => {
                        bench.jump(first.path.clone(), first.pos);
                        if !rest.is_empty() {
                            bench.report(tf("language.more_definitions", &[&rest.len().to_string()]));
                        }
                    }
                },
                Outcome::Library => bench.report(t("language.library")),
                Outcome::Stopped(family, reason) => {
                    self.failed.insert(family);
                    bench.report(tf("language.stopped", &[family.code(), &reason]));
                }
            }
        }
        wait
    }

    fn start(&mut self, bench: &mut Session<FileStore>) {
        let Some(spawn) = &self.spawn else {
            return;
        };
        let open: BTreeSet<Family> =
            bench.documents().iter().filter_map(|(path, _)| self.languages.family_of(path)).collect();
        // Gặp crate mới thì server Rust phải chạy lại mới biết nó.
        let found: BTreeSet<PathBuf> = bench
            .documents()
            .iter()
            .filter(|(path, _)| self.languages.family_of(path) == Some(Family::Rust))
            .filter_map(|(path, _)| manifest(&self.root, path))
            .collect();
        if !found.is_subset(&self.manifests) {
            self.manifests.extend(found);
            self.languages.stop(Family::Rust);
        }
        for family in open {
            let settings = self.settings.get(&family).cloned().unwrap_or_default();
            if !settings.enabled || self.failed.contains(&family) || self.languages.running(family) {
                continue;
            }
            let start = Start { family, root: &self.root, manifests: &self.manifests, command: &settings.command };
            match spawn(&start) {
                Ok(link) => self.languages.start(family, link),
                Err(error) => {
                    self.failed.insert(family);
                    bench.report(tf("language.stopped", &[family.code(), &error]));
                }
            }
        }
    }
}

/// `Cargo.toml` gần file nhất mà vẫn nằm trong thư mục đang mở.
fn manifest(root: &Path, file: &Path) -> Option<PathBuf> {
    file.ancestors().skip(1).take_while(|dir| dir.starts_with(root)).map(|dir| dir.join("Cargo.toml")).find(|m| m.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cần phpactor và php trên máy: `cargo test real_phpactor -- --ignored --nocapture`.
    /// Phpactor ghi index của nó vào thư mục cache riêng của nó.
    #[test]
    #[ignore = "chạy server thật"]
    fn real_phpactor_jumps_into_the_php_stubs() {
        let dir = std::env::temp_dir().join(format!("yisus-phpactor-{}", std::process::id()));
        let root = dir.join("work");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.php");
        let text = "<?php\nfunction own() {}\necho ltrim(' x');\nthrow new OutOfRangeException('x');\nown();\n";
        std::fs::write(&file, text).unwrap();
        let spawn = spawner(Arc::new(|| {}), Some(dir.join("library")));
        let mut server =
            spawn(&Start { family: Family::Php, root: &root, manifests: &BTreeSet::new(), command: "" }).unwrap();
        server.open(&file, text);
        for (line, col, want) in [(2, 6, "function ltrim"), (3, 12, "class OutOfRangeException"), (4, 1, "function own"), (2, 6, "function ltrim")] {
            let start = Instant::now();
            server.define(&file, Pos { line, col });
            let target = loop {
                assert!(start.elapsed() < Duration::from_secs(30), "{want}: không có trả lời");
                let found = server.poll().into_iter().find_map(|event| match event {
                    Event::Definition(targets) => Some(targets.into_iter().next()),
                    Event::Library => Some(None),
                    _ => None,
                });
                match found {
                    Some(target) => break target.unwrap_or_else(|| panic!("{want}: không mở được")),
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
            };
            let found = std::fs::read_to_string(&target.path).unwrap();
            let near: String = found.lines().skip(target.pos.line).take(20).collect::<Vec<_>>().join("\n");
            println!("{want}: {:?} {}:{}", start.elapsed(), target.path.display(), target.pos.line + 1);
            assert!(near.contains(want), "{near}");
        }
    }

    /// Họ, file đang gõ, các file khác, văn bản (`@@` là chỗ gõ), và (chữ gõ, tên phải có, có dòng import không).
    type Case = (Family, &'static str, &'static [(&'static str, &'static str)], &'static str, &'static [(&'static str, &'static str, bool)]);

    /// Cả ba server thật: `cargo test real_servers_suggest -- --ignored --nocapture`.
    #[test]
    #[ignore = "chạy server thật"]
    fn real_servers_suggest_names_and_import_lines() {
        let dir = std::env::temp_dir().join(format!("yisus-suggest-{}", std::process::id()));
        let cases: [Case; 3] = [
            (
                Family::Rust,
                "src/main.rs",
                &[("Cargo.toml", "[package]\nname=\"w\"\nversion=\"0.1.0\"\nedition=\"2021\"\n")],
                "fn helper_one() {}\nfn main() {\n    let text = String::new();\n@@\n}\n",
                &[("hel", "helper_one", false), ("text.pus", "push_str", false), ("HashM", "HashMap", true)],
            ),
            (
                Family::TypeScript,
                "a.ts",
                &[("tsconfig.json", "{}"), ("b.ts", "export function helperTwo() {}\n")],
                "export const user = { name: 1 };\n@@\n",
                &[("user.", "name", false), ("cons", "console", false), ("helperT", "helperTwo", true)],
            ),
            (
                Family::Php,
                "a.php",
                &[("composer.json", "{}"), ("b.php", "<?php\nnamespace App;\nclass Helper { function goNow() {} }\n")],
                "<?php\nnamespace Main;\n$total = 1;\n$h = new \\App\\Helper();\n@@\n",
                &[("$to", "$total", false), ("$h->", "goNow", false), ("new Helpe", "Helper (App)", true), ("throw new Overf", "OverflowException", true)],
            ),
        ];
        for (family, name, files, base, wants) in cases {
            let root = dir.join(family.code());
            let file = root.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            for (other, text) in files {
                std::fs::write(root.join(other), text).unwrap();
            }
            std::fs::write(&file, base.replace("@@", "")).unwrap();
            let manifests = if family == Family::Rust { BTreeSet::from([root.join("Cargo.toml")]) } else { BTreeSet::new() };
            let spawn = spawner(Arc::new(|| {}), None);
            let mut server = spawn(&Start { family, root: &root, manifests: &manifests, command: "" }).unwrap();
            server.open(&file, &base.replace("@@", ""));
            let line = base[..base.find("@@").unwrap()].matches('\n').count();
            for (typed, want, imports) in wants {
                server.change(&file, &base.replace("@@", typed));
                let first = Instant::now();
                // Lúc mới chạy server còn lập chỉ mục, nên hỏi lại tới khi có.
                let (found, took) = 'ask: loop {
                    let start = Instant::now();
                    server.complete(&file, Pos { line, col: typed.chars().count() }, None);
                    loop {
                        assert!(first.elapsed() < Duration::from_secs(60), "{want}: không có trong gợi ý");
                        let items = server.poll().into_iter().find_map(|event| match event {
                            Event::Completions { items, .. } => Some(items),
                            _ => None,
                        });
                        if let Some(items) = items {
                            if let Some(item) = items.into_iter().find(|item| item.label == *want) {
                                break 'ask (item, start.elapsed());
                            }
                            std::thread::sleep(Duration::from_millis(300));
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                };
                println!("{:<10} {typed:<14} {want:<12} {took:?} (sau {:?}) {}", family.code(), first.elapsed(), found.detail);
                assert_eq!(found.imports, *imports, "{found:?}");
                if found.imports && found.extra.is_empty() {
                    server.resolve_completion(&file, found.id);
                    let start = Instant::now();
                    let edits = loop {
                        assert!(start.elapsed() < Duration::from_secs(10), "{want}: không có dòng import");
                        if let Some(Event::Import(edits)) = server.poll().into_iter().find(|event| matches!(event, Event::Import(_))) {
                            break edits;
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    };
                    println!("{:<10} import {:?}", "", edits.iter().map(|edit| edit.text.as_str()).collect::<String>());
                }
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Hỏi `php` thật: `cargo test --release real_php_names -- --ignored --nocapture`.
    #[test]
    #[ignore = "chạy php thật"]
    fn real_php_names_load_without_trust_and_are_quick_to_offer() {
        let start = Instant::now();
        let mut hub = Hub::default();
        hub.languages.names = super::super::builtins::load(Arc::new(|| {})).recv().unwrap();
        let names = &hub.languages.names;
        println!("{} hàm, {} class sau {:?}", names.functions.len(), names.classes.len(), start.elapsed());
        assert!(names.classes.iter().any(|name| name == "OverflowException"));
        let text = "$biến_số = strlen($chuỗi) + $h->goNow($total);\n".repeat(20_000) + "s";
        let document = editor::Document::parse(&text);
        let at = Pos { line: document.line_count() - 1, col: 1 };
        for alone in [true, false] {
            let mut times: Vec<Duration> = (0..30)
                .map(|_| {
                    let start = Instant::now();
                    std::hint::black_box(editor::completion::domain::local::local(Family::Php, names, &document, at, alone));
                    start.elapsed()
                })
                .collect();
            times.sort();
            println!("không server={alone}: giữa {:?}, lớn nhất {:?}", times[15], times[29]);
        }
    }
}
