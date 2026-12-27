//! Mỗi file một bản JSON trong `<state>/history`, tên là SHA-256 của đường dẫn, chỉ chủ tài khoản đọc được.
//! Bản ghi kèm SHA-256 của nội dung đã lưu: nội dung khác thì lịch sử không còn đúng và bị bỏ qua.

use std::cell::RefCell;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use editor::{Change, History, HistoryStore, Pos, Step, StoreError};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const VERSION: u64 = 1;
/// Bản ghi lớn hơn mức này không phải do app ghi.
const LARGEST: u64 = 32 * 1024 * 1024;
const TOTAL: u64 = 50_000_000;
const OLDEST: Duration = Duration::from_secs(30 * 24 * 3600);

/// Từ mức này trở lên (văn bản cộng lịch sử) thì cất ở luồng riêng để giao diện không khựng.
/// Nhỏ hơn thì làm ngay còn nhanh hơn.
const BACKGROUND: usize = 256 * 1024;

pub struct Histories {
    dir: PathBuf,
    /// Lần cất đang chạy. Mỗi lúc chỉ một, nên bản sau không bao giờ bị bản trước ghi đè.
    running: RefCell<Option<JoinHandle<Result<(), StoreError>>>>,
}

impl Drop for Histories {
    /// Đóng app thì chờ cất xong.
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

impl Histories {
    pub fn new(state_dir: &Path) -> Self {
        Self { dir: state_dir.join("history"), running: RefCell::default() }
    }

    fn file(&self, path: &Path) -> PathBuf {
        // Hai đường dẫn tới cùng một file dùng chung lịch sử.
        let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.dir.join(format!("{}.json", hash(real.as_os_str().as_bytes())))
    }

    /// Chờ lần cất đang chạy, nếu có, và trả kết quả của nó.
    fn finish(&self) -> Result<(), StoreError> {
        match self.running.take().map(JoinHandle::join) {
            None | Some(Ok(Ok(()))) => Ok(()),
            Some(Ok(Err(error))) => Err(error),
            Some(Err(_)) => Err(io::Error::other("panic").into()),
        }
    }

    /// Các bản ghi, kèm lần ghi cuối và kích thước.
    fn records(&self) -> Vec<(PathBuf, SystemTime, u64)> {
        let entries = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        entries
            .filter(|entry| matches!(entry.path().extension().and_then(|e| e.to_str()), Some("json" | "tmp")))
            .filter_map(|entry| {
                let info = entry.metadata().ok().filter(fs::Metadata::is_file)?;
                Some((entry.path(), info.modified().ok()?, info.len()))
            })
            .collect()
    }

    /// Bỏ bản quá 30 ngày, rồi bỏ bản cũ nhất tới khi tổng dưới 50 MB.
    pub fn prune(&self, now: SystemTime) {
        self.prune_to(now, TOTAL);
    }

    fn prune_to(&self, now: SystemTime, limit: u64) {
        let mut records = self.records();
        records.sort_by_key(|(_, modified, _)| std::cmp::Reverse(*modified));
        let mut total = 0;
        for (path, modified, size) in records {
            total += size;
            if total > limit || now.duration_since(modified).is_ok_and(|age| age > OLDEST) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

impl HistoryStore for Histories {
    fn load(&self, path: &Path, text: &str) -> Option<History> {
        // Lỗi của lần cất trước không cản việc đọc: bản ghi cũ sẽ không khớp nội dung và bị bỏ.
        let _ = self.finish();
        let file = self.file(path);
        if file.metadata().ok()?.len() > LARGEST {
            return None;
        }
        let record: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        if record["version"].as_u64() != Some(VERSION) || record["text"].as_str() != Some(&hash(text.as_bytes())) {
            return None;
        }
        Some(History {
            undo: changes(&record["undo"])?,
            redo: changes(&record["redo"])?,
            final_newline: record["final_newline"].as_bool()?,
            crlf: record["crlf"].as_bool()?,
        })
    }

    fn save(&self, path: &Path, text: String, history: History) -> Result<(), StoreError> {
        let before = self.finish();
        let file = self.file(path);
        let steps = history.undo.iter().chain(&history.redo).flat_map(|change| &change.steps);
        if text.len() + steps.map(|step| step.text.len()).sum::<usize>() < BACKGROUND {
            return write(&file, &text, &history).and(before);
        }
        *self.running.borrow_mut() = Some(std::thread::spawn(move || write(&file, &text, &history)));
        before
    }

    fn clear(&self) -> Result<usize, StoreError> {
        let _ = self.finish();
        let records = self.records();
        for (path, _, _) in &records {
            fs::remove_file(path)?;
        }
        Ok(records.len())
    }
}

fn write(file: &Path, text: &str, history: &History) -> Result<(), StoreError> {
    if history.is_empty() {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        };
    }
    let list = |changes: &[Change]| changes.iter().map(encode).collect::<Vec<_>>();
    let record = json!({
        "version": VERSION,
        "text": hash(text.as_bytes()),
        "undo": list(&history.undo),
        "redo": list(&history.redo),
        "final_newline": history.final_newline,
        "crlf": history.crlf,
    });
    if let Some(dir) = file.parent() {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    // Không fsync: mất điện thì chỉ mất lịch sử, không mất văn bản. Đổi tên để không có bản ghi dở.
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let written = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)
        .and_then(|mut out| out.write_all(record.to_string().as_bytes()))
        .and_then(|()| fs::rename(&temp, file));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    Ok(written?)
}

fn encode(change: &Change) -> Value {
    let steps: Vec<Value> =
        change.steps.iter().map(|step| json!([step.insert, step.at.line, step.at.col, step.text])).collect();
    json!([change.before.line, change.before.col, change.after.line, change.after.col, steps])
}

/// `None` khi có bất kỳ mục nào sai dạng.
fn changes(value: &Value) -> Option<Vec<Change>> {
    let pos = |item: &Value, at: usize| {
        let number = |index: usize| usize::try_from(item.get(index)?.as_u64()?).ok();
        Some(Pos { line: number(at)?, col: number(at + 1)? })
    };
    let step = |item: &Value| {
        Some(Step { insert: item.get(0)?.as_bool()?, at: pos(item, 1)?, text: item.get(3)?.as_str()?.to_string() })
    };
    value
        .as_array()?
        .iter()
        .map(|item| {
            let steps = item.get(4)?.as_array()?.iter().map(step).collect::<Option<_>>()?;
            Some(Change { steps, before: pos(item, 0)?, after: pos(item, 2)? })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn store(tag: &str) -> Histories {
        let dir = std::env::temp_dir().join(format!("yisus-history-{}-{tag}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Histories::new(&dir)
    }

    fn sample() -> History {
        let step = Step { insert: true, at: Pos { line: 1, col: 2 }, text: "ế\"\n\t".into() };
        let change = Change { steps: vec![step], before: Pos::default(), after: Pos { line: 2, col: 1 } };
        History { undo: vec![change.clone(), change.clone()], redo: vec![change], final_newline: true, crlf: false }
    }

    #[test]
    fn a_record_comes_back_only_for_the_same_text_and_only_the_owner_can_read_it() {
        let store = store("round");
        let path = Path::new("/w/a.rs");
        store.save(path, "nội dung".into(), sample()).unwrap();
        assert_eq!(store.load(path, "nội dung"), Some(sample()));
        assert_eq!(store.load(path, "khác"), None);
        assert_eq!(store.load(Path::new("/w/b.rs"), "nội dung"), None);
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&store.dir), mode(&store.file(path))), (0o700, 0o600));
        for broken in ["", "{", "[]", r#"{"version":1,"text":"x","undo":[[1]],"redo":[]}"#] {
            fs::write(store.file(path), broken).unwrap();
            assert_eq!(store.load(path, "nội dung"), None, "{broken}");
        }
        store.save(path, "x".into(), History::default()).unwrap();
        assert!(!store.file(path).exists(), "không còn gì để hoàn tác thì bỏ bản ghi");
    }

    #[test]
    fn old_and_extra_records_are_pruned_and_clear_removes_only_records() {
        let store = store("prune");
        for name in ["/a", "/b", "/c"] {
            store.save(Path::new(name), "x".into(), sample()).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        let size = store.file(Path::new("/a")).metadata().unwrap().len();
        store.prune_to(SystemTime::now(), size * 2);
        let exists = |name: &str| store.file(Path::new(name)).exists();
        assert!(!exists("/a") && exists("/b") && exists("/c"), "bỏ bản cũ nhất trước");
        fs::write(store.dir.join("của-tôi.txt"), "x").unwrap();
        assert_eq!(store.clear().unwrap(), 2);
        assert!(store.dir.join("của-tôi.txt").exists());
        store.save(Path::new("/a"), "x".into(), sample()).unwrap();
        store.prune(SystemTime::now() + OLDEST + Duration::from_secs(60));
        assert!(!exists("/a"));
    }

    #[test]
    fn a_large_file_is_stored_in_the_background_without_losing_the_newest_record() {
        let store = store("large");
        let path = Path::new("/w/big.txt");
        let text = |n: usize| format!("{n}{}", "x".repeat(BACKGROUND * 4));
        for n in 0..5 {
            store.save(path, text(n), sample()).unwrap();
        }
        assert!(store.running.borrow().is_some());
        assert_eq!(store.load(path, &text(4)), Some(sample()), "đọc ngay vẫn thấy bản mới nhất");
        store.save(path, text(5), sample()).unwrap();
        let dir = store.dir.parent().unwrap().to_path_buf();
        drop(store);
        let again = Histories::new(&dir);
        assert_eq!(again.load(path, &text(5)), Some(sample()), "đóng app thì chờ cất xong");
        // Không ghi được: lỗi về ở lần gọi sau.
        fs::remove_dir_all(&again.dir).unwrap();
        fs::write(&again.dir, "không phải thư mục").unwrap();
        again.save(path, text(6), sample()).unwrap();
        assert!(again.save(path, text(7), sample()).is_err());
    }
}
