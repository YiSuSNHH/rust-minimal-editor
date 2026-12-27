//! Khai báo nằm trong file `.phar` (ví dụ stub của PHP mà phpactor mang theo): lấy đúng file được hỏi
//! ra thư mục cache một lần, rồi mở như file thường (ADR 0026).

use std::ffi::{OsStr, OsString};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

use super::domain::{decode, uri};

/// File lớn hơn mức này thì không lấy ra. File stub lớn nhất chỉ vài trăm KB.
const LIMIT: u64 = 8 * 1024 * 1024;

/// `$XDG_CACHE_HOME/rust-minimal-editor/library`, mặc định `~/.cache/rust-minimal-editor/library`. Xóa lúc nào cũng được.
pub fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join(crate::brand::ID).join("library"))
}

/// Lấy file từ `.phar`. `path` là PATH dùng để tìm `php`, giống PATH của server.
#[derive(Clone)]
pub struct Library {
    pub dir: PathBuf,
    pub path: OsString,
}

impl Library {
    /// Đổi mọi địa chỉ `phar://` trong một trả lời thành file đã lấy ra. Không lấy được thì giữ nguyên địa chỉ,
    /// và app sẽ báo là chưa mở được. Chạy ở luồng đọc của server, không phải luồng giao diện.
    pub fn localize(&self, message: &mut Value) {
        let Some(result) = message.get_mut("result") else {
            return;
        };
        let items = match result {
            Value::Array(list) => list.as_mut_slice(),
            other => std::slice::from_mut(other),
        };
        for item in items {
            for key in ["uri", "targetUri"] {
                if let Some(found) = item.get(key).and_then(Value::as_str).and_then(|from| self.file(from)) {
                    item[key] = Value::String(uri(&found));
                }
            }
        }
    }

    /// File trong cache ứng với một địa chỉ `phar://<file>.phar/<bên trong>`, lấy ra nếu chưa có.
    fn file(&self, from: &str) -> Option<PathBuf> {
        let whole = decode(from.strip_prefix("phar://")?)?;
        let archive = whole.ancestors().find(|part| part.extension() == Some(OsStr::new("phar")) && part.is_file())?;
        let inner = whole.strip_prefix(archive).ok()?;
        // Đường dẫn bên trong không được đi ra khỏi thư mục cache.
        if !archive.is_absolute()
            || inner.as_os_str().is_empty()
            || !inner.components().all(|part| matches!(part, Component::Normal(_)))
        {
            return None;
        }
        let target = self.dir.join(edition(archive)?).join(inner);
        if !target.is_file() {
            self.extract(archive, inner, &target)?;
        }
        Some(target)
    }

    fn extract(&self, archive: &Path, inner: &Path, target: &Path) -> Option<()> {
        let mut address = OsString::from("phar://");
        address.push(archive.join(inner));
        let php = std::env::split_paths(&self.path).map(|dir| dir.join("php")).find(|file| file.is_file())?;
        let mut child = Command::new(php)
            .args(["-r", "exit(@readfile($argv[1]) === false ? 1 : 0);", "--"])
            .arg(address)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut bytes = Vec::new();
        let read = child.stdout.take()?.take(LIMIT + 1).read_to_end(&mut bytes);
        if read.is_err() || bytes.len() as u64 > LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        if !child.wait().ok()?.success() {
            return None;
        }
        // Ghi ra tên tạm rồi đổi tên, để không bao giờ có file dở trong cache.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let folder = target.parent()?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).ok()?;
        let temp = folder.join(format!(".{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let written = std::fs::write(&temp, &bytes).and_then(|()| std::fs::rename(&temp, target));
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written.ok()
    }
}

/// Tên thư mục cache cho một bản của `archive`. File `.phar` đổi (cập nhật phiên bản) thì tên đổi theo.
fn edition(archive: &Path) -> Option<String> {
    let info = archive.metadata().ok()?;
    let mut hash = DefaultHasher::new();
    (archive, info.len(), info.mtime(), info.mtime_nsec()).hash(&mut hash);
    Some(format!("{}-{:016x}", archive.file_stem()?.to_string_lossy(), hash.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    /// Thư mục riêng có `tool.phar` giả và một `php` giả: in ra địa chỉ được hỏi và đếm số lần chạy.
    fn setup(tag: &str, script: &str) -> (PathBuf, Library) {
        let dir = std::env::temp_dir().join(format!("yisus-library-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("tool.phar"), "v1").unwrap();
        let php = dir.join("bin/php");
        std::fs::write(&php, format!("#!/bin/sh\necho x >> '{}'\n{script}\n", dir.join("runs").display())).unwrap();
        std::fs::set_permissions(&php, std::fs::Permissions::from_mode(0o755)).unwrap();
        let library = Library { dir: dir.join("cache"), path: dir.join("bin").into() };
        (dir, library)
    }

    fn runs(dir: &Path) -> usize {
        std::fs::read_to_string(dir.join("runs")).map_or(0, |text| text.lines().count())
    }

    #[test]
    fn a_file_is_taken_out_once_and_again_after_the_archive_changes() {
        let (dir, library) = setup("once", r#"printf '%s' "$4""#);
        let from = format!("phar://{}/tool.phar/stubs/a%20b.php", dir.display());
        let mut message = json!({"id": 1, "result": [{"uri": from}, {"targetUri": from}, {"uri": "file:///w/a.php"}]});
        library.localize(&mut message);
        let first = library.file(&from).unwrap();
        assert!(first.starts_with(&library.dir) && first.ends_with("stubs/a b.php"));
        assert_eq!(message["result"], json!([{"uri": uri(&first)}, {"targetUri": uri(&first)}, {"uri": "file:///w/a.php"}]));
        let asked = std::fs::read_to_string(&first).unwrap();
        assert_eq!(asked, format!("phar://{}/tool.phar/stubs/a b.php", dir.display()));
        assert_eq!(runs(&dir), 1, "lần sau lấy từ cache");
        std::fs::write(dir.join("tool.phar"), "v2 dài hơn").unwrap();
        assert_ne!(library.file(&from).unwrap(), first);
        assert_eq!(runs(&dir), 2);
    }

    #[test]
    fn paths_that_leave_the_cache_and_unknown_addresses_are_refused() {
        let (dir, library) = setup("refuse", "printf x");
        let archive = dir.join("tool.phar");
        for from in [
            format!("phar://{}/../../out.php", archive.display()),
            format!("phar://{}/%2e%2e/out.php", archive.display()),
            format!("phar://{}", archive.display()),
            format!("phar://{}/missing.phar/a.php", dir.display()),
            "phar://tool.phar/a.php".into(),
            "http://example.com/a.phar/a.php".into(),
        ] {
            assert_eq!(library.file(&from), None, "{from}");
        }
        assert_eq!(runs(&dir), 0);
    }

    #[test]
    fn a_failed_read_leaves_the_address_and_no_file_behind() {
        let (dir, library) = setup("fail", "printf half; exit 1");
        let from = format!("phar://{}/tool.phar/a.php", dir.display());
        let mut message = json!({"id": 1, "result": {"uri": from}});
        library.localize(&mut message);
        assert_eq!(message["result"]["uri"], json!(from));
        assert!(!library.dir.exists());
        let none = Library { path: OsString::new(), ..library };
        assert_eq!(none.file(&from), None, "máy không có php");
    }
}
