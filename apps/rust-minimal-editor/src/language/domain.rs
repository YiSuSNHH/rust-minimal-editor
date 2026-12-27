//! Một phía của LSP, không I/O: nhận thông điệp đã giải mã, trả thông điệp cần gửi và sự kiện cho editor.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use editor::{Action, Completion, CompletionKind, Diagnostic, Event, FileEdit, Pos, Progress, Target, TextEdit, char_col, utf16_col};
use serde_json::{Value, json};

/// Thông điệp dài hơn mức này coi như server hỏng.
const LIMIT: usize = 32 * 1024 * 1024;

/// Mọi đích trả về đều nằm ngoài file thường (ví dụ `phar://`), nên không mở được.
fn library_only(result: &Value) -> bool {
    let items: Vec<&Value> = match result {
        Value::Null => return false,
        Value::Array(list) => list.iter().collect(),
        other => vec![other],
    };
    !items.is_empty()
        && items.iter().all(|item| {
            let uri = item.get("targetUri").or_else(|| item.get("uri")).and_then(Value::as_str).unwrap_or("");
            !uri.is_empty() && !uri.starts_with("file://")
        })
}

pub fn frame(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}

/// Ghép byte đọc được thành từng thông điệp. Lỗi khi khung sai, không đọc tiếp được.
#[derive(Default)]
pub struct Frames(Vec<u8>);

impl Frames {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Value>, String> {
        self.0.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let Some(end) = self.0.windows(4).position(|w| w == b"\r\n\r\n") else {
                return if self.0.len() > 4096 { Err("header".into()) } else { Ok(out) };
            };
            let header = String::from_utf8_lossy(&self.0[..end]).to_ascii_lowercase();
            let length: usize = header
                .lines()
                .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
                .filter(|length| *length <= LIMIT)
                .ok_or("Content-Length")?;
            if self.0.len() < end + 4 + length {
                return Ok(out);
            }
            let body: Vec<u8> = self.0.drain(..end + 4 + length).skip(end + 4).collect();
            out.push(serde_json::from_slice(&body).map_err(|error| error.to_string())?);
        }
    }
}

pub fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(*byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn path_of(uri: &str) -> Option<PathBuf> {
    decode(uri.strip_prefix("file://")?)
}

/// Đường dẫn đã bỏ mã hóa `%xx`.
pub fn decode(text: &str) -> Option<PathBuf> {
    let mut rest = text.bytes();
    let mut out = Vec::new();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let hex = [rest.next()?, rest.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok().map(PathBuf::from)
}

fn language_id(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => "rust",
        Some("php") => "php",
        Some("tsx") => "typescriptreact",
        Some("jsx") => "javascriptreact",
        Some("js" | "mjs" | "cjs") => "javascript",
        _ => "typescript",
    }
}

/// Số của LSP (`CompletionItemKind`) sang loại của app.
fn completion_kind(number: u64) -> CompletionKind {
    match number {
        2..=4 => CompletionKind::Function,
        5 | 10 => CompletionKind::Field,
        6 => CompletionKind::Variable,
        7 | 8 | 13 | 22 | 25 => CompletionKind::Type,
        9 => CompletionKind::Module,
        12 | 20 | 21 => CompletionKind::Constant,
        14 => CompletionKind::Keyword,
        17 | 19 => CompletionKind::File,
        _ => CompletionKind::Other,
    }
}

enum Wanted {
    Initialize,
    Definition,
    Actions,
    Resolve,
    Command,
    Completion,
    Import(PathBuf),
}

/// Lần hỏi gợi ý khi gõ gần nhất: vị trí, và dòng chứa nó lúc hỏi để quy đổi cột.
struct Typing {
    id: u64,
    path: PathBuf,
    at: Pos,
    line: String,
}

/// Đọc văn bản của file chưa mở, để quy đổi cột.
pub type ReadFile = fn(&Path) -> Option<String>;

pub struct Client {
    pub out: Vec<Value>,
    events: Vec<Event>,
    /// Server đếm cột theo ký tự (`utf-32`) thay vì UTF-16.
    by_chars: bool,
    can_resolve: bool,
    ready: bool,
    /// Gửi sau khi server trả lời `initialize`.
    waiting: Vec<Value>,
    docs: HashMap<PathBuf, (i64, String)>,
    pending: HashMap<u64, Wanted>,
    offered: Vec<Value>,
    /// Đang chờ server gửi `workspace/applyEdit` cho lệnh người dùng vừa chọn.
    expecting: bool,
    /// Mã của lần hỏi khai báo gần nhất. Kết quả của lần khác bị bỏ.
    latest_definition: Option<u64>,
    typing: Option<Typing>,
    /// Các mục gợi ý server gửi, để hỏi thêm dòng import.
    completions: Vec<Value>,
    pub triggers: Vec<char>,
    next: u64,
    read: ReadFile,
}

impl Client {
    pub fn new(root: &Path, options: Value, read: ReadFile) -> Self {
        let mut client = Self {
            out: Vec::new(),
            events: Vec::new(),
            by_chars: false,
            can_resolve: false,
            ready: false,
            waiting: Vec::new(),
            docs: HashMap::new(),
            pending: HashMap::new(),
            offered: Vec::new(),
            expecting: false,
            latest_definition: None,
            typing: None,
            completions: Vec::new(),
            triggers: Vec::new(),
            next: 0,
            read,
        };
        let id = client.expect(Wanted::Initialize);
        let name = root.file_name().map_or_else(|| "/".into(), |n| n.to_string_lossy().into_owned());
        client.out.push(json!({"jsonrpc": "2.0", "id": id, "method": "initialize", "params": {
            "processId": std::process::id(),
            "rootUri": uri(root),
            "workspaceFolders": [{"uri": uri(root), "name": name}],
            "initializationOptions": options,
            "capabilities": {
                "general": {"positionEncodings": ["utf-32", "utf-16"]},
                "window": {"workDoneProgress": true},
                "workspace": {"configuration": true, "applyEdit": true, "workspaceEdit": {"documentChanges": true}},
                "textDocument": {
                    "publishDiagnostics": {},
                    "completion": {
                        "contextSupport": true,
                        "completionItem": {
                            "snippetSupport": false,
                            "labelDetailsSupport": true,
                            "resolveSupport": {"properties": ["additionalTextEdits"]}
                        }
                    },
                    "codeAction": {
                        "codeActionLiteralSupport": {"codeActionKind": {"valueSet": ["quickfix", "refactor", "source"]}},
                        "resolveSupport": {"properties": ["edit"]},
                        "dataSupport": true
                    }
                }
            }
        }}));
        client
    }

    pub fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn expect(&mut self, wanted: Wanted) -> u64 {
        self.next += 1;
        self.pending.insert(self.next, wanted);
        self.next
    }

    fn send(&mut self, message: Value) {
        if self.ready { self.out.push(message) } else { self.waiting.push(message) }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn open(&mut self, path: &Path, text: &str) {
        self.docs.insert(path.to_path_buf(), (1, text.to_string()));
        self.notify("textDocument/didOpen", json!({"textDocument": {
            "uri": uri(path), "languageId": language_id(path), "version": 1, "text": text}}));
    }

    pub fn change(&mut self, path: &Path, text: &str) {
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        *doc = (doc.0 + 1, text.to_string());
        let version = doc.0;
        self.notify("textDocument/didChange", json!({
            "textDocument": {"uri": uri(path), "version": version}, "contentChanges": [{"text": text}]}));
    }

    pub fn save(&mut self, path: &Path) {
        self.notify("textDocument/didSave", json!({"textDocument": {"uri": uri(path)}}));
    }

    pub fn close(&mut self, path: &Path) {
        self.docs.remove(path);
        self.notify("textDocument/didClose", json!({"textDocument": {"uri": uri(path)}}));
    }

    fn line_of(&self, path: &Path, line: usize) -> String {
        let pick = |text: &str| text.split('\n').nth(line).map(|l| l.trim_end_matches('\r').to_string());
        match self.docs.get(path) {
            Some((_, text)) => pick(text),
            None => (self.read)(path).as_deref().and_then(pick),
        }
        .unwrap_or_default()
    }

    fn pos(&self, path: &Path, value: &Value) -> Option<Pos> {
        let line = value.get("line")?.as_u64()? as usize;
        let units = value.get("character")?.as_u64()? as usize;
        let col = if self.by_chars { units } else { char_col(&self.line_of(path, line), units) };
        Some(Pos { line, col })
    }

    fn wire(&self, path: &Path, at: Pos) -> Value {
        let col = if self.by_chars { at.col } else { utf16_col(&self.line_of(path, at.line), at.col) };
        json!({"line": at.line, "character": col})
    }

    /// Hỏi nơi ký hiệu tại `at` được khai báo. Hỏi mới thay cho hỏi cũ.
    pub fn define(&mut self, path: &Path, at: Pos) {
        let position = self.wire(path, at);
        let id = self.expect(Wanted::Definition);
        self.latest_definition = Some(id);
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/definition", "params": {
            "textDocument": {"uri": uri(path)}, "position": position}}));
    }

    /// Khai báo trong trả lời: `null`, một `Location`, hoặc danh sách `Location`/`LocationLink`.
    /// `LocationLink` lấy `targetSelectionRange` (tên của khai báo), không lấy cả khối.
    fn targets(&self, result: &Value) -> Vec<Target> {
        let items: Vec<&Value> = match result {
            Value::Null => Vec::new(),
            Value::Array(list) => list.iter().collect(),
            other => vec![other],
        };
        items
            .into_iter()
            .filter_map(|item| {
                let (uri, range) = match item.get("targetUri") {
                    Some(uri) => (uri.as_str()?, item.get("targetSelectionRange").or_else(|| item.get("targetRange"))?),
                    None => (item.get("uri")?.as_str()?, item.get("range")?),
                };
                let path = path_of(uri)?;
                let pos = self.pos(&path, &range["start"])?;
                Some(Target { path, pos })
            })
            .collect()
    }

    pub fn actions(&mut self, path: &Path, at: Pos, diagnostics: &[Diagnostic]) {
        let raw: Vec<Value> = diagnostics.iter().filter_map(|d| serde_json::from_str(&d.raw).ok()).collect();
        let here = self.wire(path, at);
        // Có lỗi ở dòng này thì hỏi cho đoạn của lỗi gần con trỏ nhất, vì nhiều server chỉ gợi ý khi đúng đoạn.
        let range = diagnostics
            .iter()
            .min_by_key(|d| (d.start.col.abs_diff(at.col), !d.error))
            .map(|d| json!({"start": self.wire(path, d.start), "end": self.wire(path, d.end)}))
            .unwrap_or_else(|| json!({"start": here, "end": here}));
        let id = self.expect(Wanted::Actions);
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/codeAction", "params": {
            "textDocument": {"uri": uri(path)}, "range": range, "context": {"diagnostics": raw}}}));
    }

    pub fn complete(&mut self, path: &Path, at: Pos, sign: Option<char>) {
        let position = self.wire(path, at);
        let id = self.expect(Wanted::Completion);
        self.typing = Some(Typing { id, path: path.to_path_buf(), at, line: self.line_of(path, at.line) });
        let context = match sign {
            Some(sign) => json!({"triggerKind": 2, "triggerCharacter": sign}),
            None => json!({"triggerKind": 1}),
        };
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/completion", "params": {
            "textDocument": {"uri": uri(path)}, "position": position, "context": context}}));
    }

    pub fn resolve_completion(&mut self, path: &Path, item: u64) {
        let Some(item) = self.completions.get(item as usize).cloned() else {
            return;
        };
        let id = self.expect(Wanted::Import(path.to_path_buf()));
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": "completionItem/resolve", "params": item}));
    }

    fn text_edits(&self, path: &Path, list: &Value) -> Option<Vec<TextEdit>> {
        let list = list.as_array().map_or(&[][..], Vec::as_slice);
        list.iter()
            .map(|item| {
                Some(TextEdit {
                    start: self.pos(path, &item["range"]["start"])?,
                    end: self.pos(path, &item["range"]["end"])?,
                    text: item["newText"].as_str()?.replace("\r\n", "\n"),
                })
            })
            .collect()
    }

    /// Trả lời gợi ý khi gõ. Lỗi (ví dụ văn bản vừa đổi) coi như danh sách rỗng chưa đủ, gõ tiếp thì hỏi lại.
    fn take_completions(&mut self, message: &mut Value) {
        let Some(typing) = self.typing.take() else {
            return;
        };
        let failed = message.get("error").is_some();
        let mut result = message["result"].take();
        let incomplete = failed || result["isIncomplete"] == true;
        let list = if result.is_array() { result.take() } else { result["items"].take() };
        self.completions = match list {
            Value::Array(list) => list,
            _ => Vec::new(),
        };
        let items: Vec<Completion> = self
            .completions
            .iter()
            .enumerate()
            .filter_map(|(id, item)| self.completion(id as u64, item, &typing))
            .collect();
        self.events.push(Event::Completions { items, incomplete });
    }

    fn completion(&self, id: u64, item: &Value, typing: &Typing) -> Option<Completion> {
        let label = item["label"].as_str()?.trim().to_string();
        let text = |value: &Value| value.as_str().filter(|text| !text.is_empty()).map(str::to_string);
        // Mẫu có chỗ điền (snippet) thì app chưa dùng được, chỉ chèn tên.
        let snippet = item["insertTextFormat"] == 2;
        let edit = &item["textEdit"];
        let insert = if snippet { None } else { text(&edit["newText"]).or_else(|| text(&item["insertText"])) };
        let col = |value: &Value| -> Option<Pos> {
            let units = value["character"].as_u64()? as usize;
            let col = if self.by_chars { units } else { char_col(&typing.line, units) };
            (value["line"].as_u64()? as usize == typing.at.line).then_some(Pos { line: typing.at.line, col })
        };
        let more = &item["labelDetails"];
        let extra = self.text_edits(&typing.path, &item["additionalTextEdits"])?;
        let source = text(&more["detail"]).or_else(|| text(&more["description"]));
        Some(Completion {
            id,
            detail: text(&more["detail"]).or_else(|| text(&item["detail"])).or_else(|| text(&more["description"])).unwrap_or_default(),
            kind: completion_kind(item["kind"].as_u64().unwrap_or(0)),
            filter: text(&item["filterText"]).unwrap_or_else(|| label.clone()),
            sort: text(&item["sortText"]).unwrap_or_else(|| label.clone()),
            insert: insert.or_else(|| text(&item["filterText"])).unwrap_or_else(|| label.clone()).replace("\r\n", "\n"),
            range: col(&edit["range"]["start"]).zip(col(&edit["range"]["end"])),
            // Server chỉ kèm cả `data` lẫn nơi import cho mục cần thêm dòng import.
            imports: !extra.is_empty() || (item.get("data").is_some() && source.is_some()),
            extra,
            label,
        })
    }

    pub fn run(&mut self, chosen: u64) {
        let Some(action) = self.offered.get(chosen as usize).cloned() else {
            return;
        };
        if action.get("edit").is_some() {
            return self.take_edit(&action["edit"]);
        }
        if action.get("data").is_some() && self.can_resolve {
            let id = self.expect(Wanted::Resolve);
            return self.send(json!({"jsonrpc": "2.0", "id": id, "method": "codeAction/resolve", "params": action}));
        }
        self.command(&action);
    }

    /// Lệnh của gợi ý: hoặc nằm trong `command`, hoặc cả gợi ý là một `Command`.
    fn command(&mut self, action: &Value) {
        let command = if action["command"].is_string() { action } else { &action["command"] };
        if !command["command"].is_string() {
            return self.events.push(Event::Refused);
        }
        let params = json!({"command": command["command"], "arguments": command["arguments"]});
        self.expecting = true;
        let id = self.expect(Wanted::Command);
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": "workspace/executeCommand", "params": params}));
    }

    fn take_edit(&mut self, edit: &Value) {
        match self.parse_edit(edit) {
            Some(files) if !files.is_empty() => self.events.push(Event::Edit(files)),
            _ => self.events.push(Event::Refused),
        }
    }

    /// Chỉ nhận sửa chữ. Tạo, đổi tên, xóa file hoặc đường dẫn lạ thì từ chối cả bản sửa.
    fn parse_edit(&self, edit: &Value) -> Option<Vec<FileEdit>> {
        let mut parts: Vec<(&str, &Value)> = Vec::new();
        if let Some(changes) = edit.get("documentChanges").and_then(Value::as_array) {
            for change in changes {
                if change.get("kind").is_some() {
                    return None;
                }
                parts.push((change["textDocument"]["uri"].as_str()?, &change["edits"]));
            }
        } else {
            parts.extend(edit.get("changes")?.as_object()?.iter().map(|(uri, edits)| (uri.as_str(), edits)));
        }
        let mut files: Vec<FileEdit> = Vec::new();
        for (address, edits) in parts {
            let path = path_of(address)?;
            let mut list = Vec::new();
            for item in edits.as_array()? {
                list.push(TextEdit {
                    start: self.pos(&path, &item["range"]["start"])?,
                    end: self.pos(&path, &item["range"]["end"])?,
                    text: item["newText"].as_str()?.replace("\r\n", "\n"),
                });
            }
            match files.iter_mut().find(|file| file.path == path) {
                Some(file) => file.edits.extend(list),
                None => files.push(FileEdit { path, edits: list }),
            }
        }
        Some(files)
    }

    pub fn receive(&mut self, mut message: Value) {
        let method = message.get("method").and_then(Value::as_str).map(str::to_string);
        match (method, message.get("id").cloned()) {
            (Some(method), Some(id)) => self.request(&method, id, &message["params"]),
            (Some(method), None) => {
                if method == "textDocument/publishDiagnostics" {
                    self.diagnostics(&message["params"]);
                } else if method == "$/progress" {
                    self.progress(&message["params"]);
                }
            }
            (None, Some(id)) => {
                let Some(wanted) = id.as_u64().and_then(|id| self.pending.remove(&id)) else {
                    return;
                };
                // Khai báo của lần hỏi đã bị thay thế thì không dùng nữa.
                if matches!(wanted, Wanted::Definition) && id.as_u64() != self.latest_definition {
                    return;
                }
                if matches!(wanted, Wanted::Completion) {
                    // Lần hỏi đã bị thay thế thì không dùng nữa.
                    if self.typing.as_ref().map(|typing| typing.id) == id.as_u64() {
                        self.take_completions(&mut message);
                    }
                    return;
                }
                self.response(wanted, &message);
            }
            (None, None) => {}
        }
    }

    /// Yêu cầu từ server. Không nhận thì trả lỗi, để server không đứng chờ.
    fn request(&mut self, method: &str, id: Value, params: &Value) {
        let result = match method {
            "workspace/configuration" => Value::Array(vec![Value::Null; params["items"].as_array().map_or(0, Vec::len)]),
            "client/registerCapability" | "client/unregisterCapability" | "window/workDoneProgress/create" => Value::Null,
            "workspace/applyEdit" => {
                let wanted = std::mem::take(&mut self.expecting);
                if wanted {
                    self.take_edit(&params["edit"]);
                }
                json!({"applied": wanted})
            }
            _ => {
                let error = json!({"code": -32601, "message": "not supported"});
                return self.out.push(json!({"jsonrpc": "2.0", "id": id, "error": error}));
            }
        };
        self.out.push(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn response(&mut self, wanted: Wanted, message: &Value) {
        let result = &message["result"];
        match wanted {
            Wanted::Initialize => {
                if message.get("error").is_some() {
                    return self.events.push(Event::Stopped(message["error"]["message"].to_string()));
                }
                let can = &result["capabilities"];
                self.by_chars = can["positionEncoding"] == "utf-32";
                self.triggers = can["completionProvider"]["triggerCharacters"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|sign| sign.as_str()?.chars().next())
                    .collect();
                self.can_resolve = can["codeActionProvider"]["resolveProvider"] == true;
                self.ready = true;
                self.out.push(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
                self.out.append(&mut self.waiting);
            }
            Wanted::Definition => {
                let targets = self.targets(result);
                let event = if targets.is_empty() && library_only(result) {
                    Event::Library
                } else {
                    Event::Definition(targets)
                };
                self.events.push(event);
            }
            Wanted::Actions => {
                self.offered = result.as_array().cloned().unwrap_or_default();
                let list = self
                    .offered
                    .iter()
                    .enumerate()
                    .filter(|(_, action)| action.get("disabled").is_none())
                    .filter_map(|(id, action)| Some(Action { id: id as u64, title: action["title"].as_str()?.to_string() }))
                    .collect();
                self.events.push(Event::Actions(list));
            }
            Wanted::Resolve => match result.get("edit") {
                Some(edit) => self.take_edit(edit),
                None => self.command(result),
            },
            // Đã trả lời ở `receive`.
            Wanted::Completion => {}
            Wanted::Import(path) => {
                if let Some(edits) = self.text_edits(&path, &result["additionalTextEdits"]).filter(|edits| !edits.is_empty()) {
                    self.events.push(Event::Import(edits));
                }
            }
            Wanted::Command => {
                self.expecting = false;
                if message.get("error").is_some() {
                    self.events.push(Event::Refused);
                }
            }
        }
    }

    fn diagnostics(&mut self, params: &Value) {
        let Some(path) = params["uri"].as_str().and_then(path_of) else {
            return;
        };
        let items = params["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            // Gợi ý mờ (mức 3, 4) không vẽ.
            .filter(|item| item["severity"].as_u64().unwrap_or(1) <= 2)
            .filter_map(|item| {
                Some(Diagnostic {
                    start: self.pos(&path, &item["range"]["start"])?,
                    end: self.pos(&path, &item["range"]["end"])?,
                    error: item["severity"].as_u64().unwrap_or(1) == 1,
                    message: item["message"].as_str()?.to_string(),
                    raw: item.to_string(),
                })
            })
            .collect();
        self.events.push(Event::Diagnostics { path, items });
    }

    /// Việc nền (`$/progress`). Mã việc là chuỗi hoặc số; kiểu khác thì bỏ.
    fn progress(&mut self, params: &Value) {
        let token = match &params["token"] {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => return,
        };
        let value = &params["value"];
        let percent = value["percentage"].as_u64().map(|percent| percent.min(100) as u32);
        let text = |key: &str| value[key].as_str().map(str::to_string);
        let progress = match value["kind"].as_str() {
            Some("begin") => Progress::Begin { token, title: text("title").unwrap_or_default(), percent },
            Some("report") => Progress::Report { token, message: text("message"), percent },
            Some("end") => Progress::End { token },
            _ => return,
        };
        self.events.push(Event::Progress(progress));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(encoding: &str) -> Client {
        let mut client = Client::new(Path::new("/w"), Value::Null, |_| None);
        client.open(Path::new("/w/a.ts"), "const 😀x = 1;\n");
        assert_eq!(client.out.len(), 1, "chưa initialize thì giữ lại");
        client.receive(json!({"id": 1, "result": {"capabilities": {"positionEncoding": encoding}}}));
        assert_eq!(client.out.len(), 3);
        client.out.clear();
        client
    }

    fn range(a: u64, b: u64) -> Value {
        json!({"start": {"line": 0, "character": a}, "end": {"line": 0, "character": b}})
    }

    #[test]
    fn frames_arrive_in_pieces_and_garbage_is_an_error() {
        let bytes = [frame(&json!({"a": 1})), frame(&json!({"b": "ế"}))].concat();
        let mut frames = Frames::default();
        let mut got = Vec::new();
        for piece in bytes.chunks(7) {
            got.extend(frames.push(piece).unwrap());
        }
        assert_eq!(got, [json!({"a": 1}), json!({"b": "ế"})]);
        assert!(Frames::default().push(b"Content-Length: 3\r\n\r\n{{{").is_err());
        assert!(Frames::default().push(b"Content-Length: 999999999999\r\n\r\n").is_err());
    }

    #[test]
    fn uris_round_trip() {
        let path = Path::new("/work/a b/ghi chú#1.ts");
        assert_eq!(path_of(&uri(path)).unwrap(), path);
        assert!(path_of("http://x").is_none());
    }

    fn answer_id(client: &Client) -> u64 {
        client.out.last().unwrap()["id"].as_u64().unwrap()
    }

    #[test]
    fn a_definition_from_either_reply_shape_gives_the_name_position_with_utf16_columns() {
        let mut client = ready("utf-16");
        client.define(Path::new("/w/a.ts"), Pos { line: 0, col: 7 });
        let id = answer_id(&client);
        // Dòng "const 😀x = 1;": 'x' ở cột 7 theo ký tự, 8 theo UTF-16. LocationLink dùng targetSelectionRange.
        client.receive(json!({"id": id, "result": [
            {"targetUri": "file:///w/a.ts", "targetRange": range(0, 14), "targetSelectionRange": range(8, 9)},
            {"uri": "file:///w/b.ts", "range": range(0, 2)}
        ]}));
        let events = client.events();
        assert_eq!(events, vec![Event::Definition(vec![
            Target { path: PathBuf::from("/w/a.ts"), pos: Pos { line: 0, col: 7 } },
            Target { path: PathBuf::from("/w/b.ts"), pos: Pos { line: 0, col: 0 } },
        ])]);
    }

    #[test]
    fn a_definition_only_in_a_bundled_library_is_reported_as_library() {
        let mut client = ready("utf-16");
        client.define(Path::new("/w/a.php"), Pos::default());
        let id = answer_id(&client);
        client.receive(json!({"id": id, "result": {"uri": "phar:///x/phpactor.phar/vendor/stubs/standard.php", "range": range(929, 930)}}));
        assert_eq!(client.events(), vec![Event::Library]);
    }

    #[test]
    fn no_declaration_is_an_empty_answer_and_a_newer_question_drops_the_older_answer() {
        let mut client = ready("utf-16");
        client.define(Path::new("/w/a.ts"), Pos::default());
        let old = answer_id(&client);
        client.define(Path::new("/w/a.ts"), Pos::default());
        let new = answer_id(&client);
        client.receive(json!({"id": old, "result": {"uri": "file:///w/c.ts", "range": range(0, 1)}}));
        assert!(client.events().is_empty(), "trả lời của lần hỏi cũ bị bỏ");
        client.receive(json!({"id": new, "result": null}));
        assert_eq!(client.events(), vec![Event::Definition(Vec::new())]);
    }

    #[test]
    fn progress_from_the_server_becomes_begin_report_and_end() {
        let mut client = ready("utf-16");
        client.receive(json!({"method": "$/progress", "params": {"token": "rustAnalyzer/Indexing",
            "value": {"kind": "begin", "title": "Indexing", "percentage": 0}}}));
        client.receive(json!({"method": "$/progress", "params": {"token": 7,
            "value": {"kind": "report", "message": "crate graph", "percentage": 150}}}));
        client.receive(json!({"method": "$/progress", "params": {"token": "rustAnalyzer/Indexing", "value": {"kind": "end"}}}));
        client.receive(json!({"method": "$/progress", "params": {"token": [], "value": {"kind": "end"}}}));
        let events = client.events();
        assert_eq!(events, vec![
            Event::Progress(Progress::Begin { token: "rustAnalyzer/Indexing".into(), title: "Indexing".into(), percent: Some(0) }),
            Event::Progress(Progress::Report { token: "7".into(), message: Some("crate graph".into()), percent: Some(100) }),
            Event::Progress(Progress::End { token: "rustAnalyzer/Indexing".into() }),
        ]);
    }

    #[test]
    fn utf16_columns_from_the_server_become_character_columns() {
        let mut client = ready("utf-16");
        client.receive(json!({"method": "textDocument/publishDiagnostics", "params": {"uri": "file:///w/a.ts",
            "diagnostics": [{"range": range(8, 9), "message": "x"}, {"range": range(0, 1), "message": "mờ", "severity": 4}]}}));
        let events = client.events();
        let [Event::Diagnostics { items, .. }] = events.as_slice() else { panic!("{events:?}") };
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].start.col, items[0].end.col), (7, 8));
    }

    #[test]
    fn a_command_action_applies_only_the_edit_it_asked_for() {
        let mut client = ready("utf-16");
        let edit = json!({"changes": {"file:///w/a.ts": [{"range": range(0, 0), "newText": "u\n"}]}});
        let apply = json!({"id": "s1", "method": "workspace/applyEdit", "params": {"edit": edit}});
        client.receive(apply.clone());
        assert_eq!(client.out.pop().unwrap()["result"]["applied"], false, "tự gửi thì từ chối");
        client.actions(Path::new("/w/a.ts"), Pos::default(), &[]);
        client.receive(json!({"id": 2, "result": [{"title": "Import", "command": {"command": "imp", "arguments": [1]}}]}));
        assert!(matches!(client.events().as_slice(), [Event::Actions(list)] if list.len() == 1));
        client.run(0);
        assert_eq!(client.out.last().unwrap()["method"], "workspace/executeCommand");
        client.receive(apply);
        assert_eq!(client.out.pop().unwrap()["result"]["applied"], true);
        assert!(matches!(client.events().as_slice(), [Event::Edit(files)] if files[0].edits[0].text == "u\n"));
    }

    #[test]
    fn creating_or_renaming_files_is_refused() {
        let mut client = ready("utf-32");
        client.take_edit(&json!({"documentChanges": [{"kind": "create", "uri": "file:///w/new.ts"}]}));
        assert_eq!(client.events(), [Event::Refused]);
    }

    #[test]
    fn completion_replies_become_names_with_ranges_details_and_imports() {
        let mut client = ready("utf-16");
        client.triggers.clear();
        // Dòng "const 😀x = 1;": con trỏ sau `x` ở cột 8 theo ký tự, 9 theo UTF-16.
        client.complete(Path::new("/w/a.ts"), Pos { line: 0, col: 8 }, Some('.'));
        let sent = client.out.last().unwrap();
        assert_eq!(sent["params"]["position"]["character"], 9);
        assert_eq!(sent["params"]["context"]["triggerCharacter"], ".");
        let id = answer_id(&client);
        client.receive(json!({"id": id, "result": {"isIncomplete": true, "items": [
            {"label": "xa", "kind": 3, "detail": "fn()", "textEdit": {"range": range(8, 9), "newText": "xa"}, "data": 1, "labelDetails": {}},
            {"label": "xb", "labelDetails": {"description": "./b"}, "data": 2},
            {"label": "xc (App)", "insertText": "xc", "additionalTextEdits": [{"range": range(0, 0), "newText": "use App\\xc;"}]},
            {"label": "xd", "insertTextFormat": 2, "insertText": "xd(${1:a})"},
            {"kind": 3}
        ]}}));
        let events = client.events();
        let [Event::Completions { items, incomplete: true }] = events.as_slice() else { panic!("{events:?}") };
        let brief: Vec<_> = items.iter().map(|i| (i.label.as_str(), i.insert.as_str(), i.detail.as_str(), i.imports)).collect();
        assert_eq!(brief, [("xa", "xa", "fn()", false), ("xb", "xb", "./b", true), ("xc (App)", "xc", "", true), ("xd", "xd", "", false)]);
        assert_eq!(items[0].range, Some((Pos { line: 0, col: 7 }, Pos { line: 0, col: 8 })));
        client.resolve_completion(Path::new("/w/a.ts"), items[1].id);
        let sent = client.out.last().unwrap();
        assert_eq!((sent["method"].as_str(), sent["params"]["data"].as_u64()), (Some("completionItem/resolve"), Some(2)));
        let id = answer_id(&client);
        client.receive(json!({"id": id, "result": {"additionalTextEdits": [{"range": range(0, 0), "newText": "import"}]}}));
        assert!(matches!(client.events().as_slice(), [Event::Import(edits)] if edits[0].text == "import"));
    }

    #[test]
    fn an_older_completion_reply_is_dropped_and_an_error_asks_again() {
        let mut client = ready("utf-32");
        let ask = |client: &mut Client| {
            client.complete(Path::new("/w/a.ts"), Pos::default(), None);
            answer_id(client)
        };
        let old = ask(&mut client);
        let new = ask(&mut client);
        client.receive(json!({"id": old, "result": [{"label": "cũ"}]}));
        assert!(client.events().is_empty());
        client.receive(json!({"id": new, "error": {"code": -32801, "message": "content modified"}}));
        assert_eq!(client.events(), [Event::Completions { items: Vec::new(), incomplete: true }]);
    }

    /// Phần chạy trên luồng giao diện mỗi lần hỏi và nhận: `cargo test --release suggest_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "đo thời gian"]
    fn suggest_cost() {
        for kb in [10usize, 100, 1000] {
            let document = editor::Document::parse(&"let một_dòng = gì_đó(1, 2, 3);\n".repeat(kb * 1000 / 40));
            let path = Path::new("/w/a.ts");
            let mut client = ready("utf-16");
            client.open(path, "");
            let items: Vec<Value> = (0..1000)
                .map(|n| json!({"label": format!("name{n}"), "kind": 3, "data": n, "textEdit": {"range": range(0, 1), "newText": format!("name{n}")}}))
                .collect();
            let (mut ask, mut take) = (Vec::new(), Vec::new());
            for _ in 0..30 {
                let start = std::time::Instant::now();
                client.change(path, &document.to_text());
                client.complete(path, Pos { line: document.line_count() - 1, col: 0 }, None);
                let id = answer_id(&client);
                client.out.drain(..).for_each(|message| drop(std::hint::black_box(frame(&message))));
                ask.push(start.elapsed());
                let reply = json!({"id": id, "result": {"isIncomplete": true, "items": items}});
                let start = std::time::Instant::now();
                client.receive(reply);
                std::hint::black_box(client.events());
                take.push(start.elapsed());
            }
            ask.sort();
            take.sort();
            println!("{kb} KB: hỏi giữa {:?}, lớn nhất {:?}; nhận 1.000 mục giữa {:?}, lớn nhất {:?}", ask[15], ask[29], take[15], take[29]);
        }
    }
}
