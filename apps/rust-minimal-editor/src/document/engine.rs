//! Adapter đọc và ghi file trên Linux. Ghi nguyên tử: file tạm, fsync, giữ quyền, rename.

use crate::i18n::t;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use editor::{DirectoryReader, DocumentStore, Entry, Stamp, StoreError, Writing, Written};

/// Quyền dùng cho file mới. Umask của người dùng vẫn được áp dụng khi tạo.
const NEW_FILE_MODE: u32 = 0o644;

pub struct FileStore;

fn stamp_of(meta: &fs::Metadata) -> Stamp {
    Stamp {
        device: meta.dev(),
        inode: meta.ino(),
        len: meta.len(),
        modified: (meta.mtime(), meta.mtime_nsec()),
    }
}

/// Đích thật của `path`. Symlink được theo tới cùng, link không bị thay.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(target) => Ok(target),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok() {
                Err(io::Error::other(t("document.symlink_missing")))
            } else {
                Ok(path.to_path_buf())
            }
        }
        Err(error) => Err(error),
    }
}

impl DocumentStore for FileStore {
    fn stamp(&self, path: &Path) -> Result<Option<Stamp>, StoreError> {
        match fs::metadata(path) {
            Ok(meta) => Ok(Some(stamp_of(&meta))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if fs::symlink_metadata(path).is_ok() {
                    Err(io::Error::other(t("document.symlink_missing")).into())
                } else {
                    Ok(None)
                }
            }
            Err(error) => Err(error.into()),
        }
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, StoreError> {
        Ok(fs::read(path)?)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<Stamp, StoreError> {
        let target = resolve(path)?;
        let existing = fs::metadata(&target).ok();
        if let Some(links) = existing.as_ref().map(MetadataExt::nlink).filter(|links| *links > 1) {
            return Err(StoreError::HardLinked { links });
        }
        let mode = existing
            .as_ref()
            .map_or(NEW_FILE_MODE, |meta| meta.permissions().mode() & 0o7777);
        let dir = target
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = target
            .file_name()
            .ok_or_else(|| io::Error::other(t("document.no_file_name")))?;
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let temp = dir.join(format!(".{}.yisus-tmp-{}-{nonce}", name.to_string_lossy(), std::process::id()));

        if let Err(error) = write_temp(&temp, bytes, mode) {
            let _ = fs::remove_file(&temp);
            return Err(error.into());
        }
        if let Err(error) = fs::rename(&temp, &target) {
            let _ = fs::remove_file(&temp);
            return Err(error.into());
        }
        // Ghi nhận rename xuống đĩa. Lỗi ở bước này không làm file cũ hay mới bị hỏng.
        if let Ok(directory) = File::open(dir) {
            let _ = directory.sync_all();
        }
        let meta = fs::metadata(&target)?;
        Ok(stamp_of(&meta))
    }

    fn write_later(&self, path: &Path, text: String, expected: Option<Stamp>) -> Result<Box<dyn Writing>, String> {
        let path = path.to_path_buf();
        let run = move || {
            let stamp = match FileStore.stamp(&path) {
                Ok(now) if now == expected => FileStore.write(&path, text.as_bytes()).map(Some),
                Ok(_) => Ok(None),
                Err(error) => Err(error),
            };
            Written { stamp, text }
        };
        Ok(Box::new(Background(Some(std::thread::spawn(run)))))
    }
}

/// Lần ghi chạy trong một luồng riêng.
#[derive(Debug)]
struct Background(Option<JoinHandle<Written>>);

impl Writing for Background {
    fn finish(&mut self, wait: bool) -> Option<Written> {
        let thread = self.0.take_if(|thread| wait || thread.is_finished())?;
        Some(thread.join().unwrap_or_else(|_| Written {
            stamp: Err(io::Error::other("panic").into()),
            text: String::new(),
        }))
    }
}

impl DirectoryReader for FileStore {
    fn read_dir(&self, path: &Path) -> Result<Vec<Entry>, StoreError> {
        let entries = fs::read_dir(path)?;
        Ok(entries
            .filter_map(Result::ok)
            .map(|entry| Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                // Theo symlink để liên kết tới thư mục vẫn mở được như thư mục.
                is_dir: entry.path().is_dir(),
            })
            .collect())
    }
}

fn write_temp(temp: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::set_permissions(temp, Permissions::from_mode(mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_background_write_gives_up_when_the_file_changed_meanwhile() {
        let dir = scratch("later");
        let file = dir.join("a.txt");
        fs::write(&file, "cũ").unwrap();
        let seen = FileStore.stamp(&file).unwrap();
        fs::write(&file, "ngoài sửa").unwrap();
        let done = FileStore.write_later(&file, "của tôi".into(), seen).unwrap().finish(true).unwrap();
        assert!(matches!(done.stamp, Ok(None)));
        assert_eq!((fs::read_to_string(&file).unwrap().as_str(), done.text.as_str()), ("ngoài sửa", "của tôi"));
        let seen = FileStore.stamp(&file).unwrap();
        let mut job = FileStore.write_later(&file, "của tôi".into(), seen).unwrap();
        let done = job.finish(true).unwrap();
        assert_eq!(done.stamp.unwrap(), FileStore.stamp(&file).unwrap());
        assert!(job.finish(true).is_none(), "kết quả chỉ trả một lần");
        assert_eq!(fs::read_to_string(&file).unwrap(), "của tôi");
    }

    /// Thư mục riêng cho từng test, nằm trong target của crate để không đụng /tmp.
    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-files")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_through_symlink_keeps_link_and_mode() {
        let dir = scratch("symlink");
        let target = dir.join("real.md");
        let link = dir.join("link.md");
        fs::write(&target, b"old").unwrap();
        fs::set_permissions(&target, Permissions::from_mode(0o600)).unwrap();
        symlink(&target, &link).unwrap();

        FileStore.write(&link, b"new").unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);
        let leftovers: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).collect();
        assert_eq!(leftovers.len(), 2, "no temp file left behind");
    }

    #[test]
    fn refuses_hard_linked_file() {
        let dir = scratch("hardlink");
        let file = dir.join("a.txt");
        let other = dir.join("b.txt");
        fs::write(&file, b"keep").unwrap();
        fs::hard_link(&file, &other).unwrap();

        let error = FileStore.write(&file, b"changed").unwrap_err();

        assert!(matches!(error, StoreError::HardLinked { links: 2 }));
        assert_eq!(fs::read(&other).unwrap(), b"keep");
    }

    #[test]
    fn failed_write_keeps_original_and_removes_temp() {
        let dir = scratch("missing-dir");
        let missing = dir.join("nope").join("x.md");
        assert!(FileStore.write(&missing, b"data").is_err());
        assert!(!dir.join("nope").exists());
    }

    #[test]
    fn dangling_symlink_is_reported() {
        let dir = scratch("dangling");
        let link = dir.join("broken.md");
        symlink(dir.join("gone.md"), &link).unwrap();
        assert!(FileStore.stamp(&link).is_err());
        assert!(FileStore.write(&link, b"x").is_err());
        assert!(!dir.join("gone.md").exists());
    }

    #[test]
    fn stamp_changes_after_external_write() {
        let dir = scratch("stamp");
        let file = dir.join("n.md");
        fs::write(&file, b"one").unwrap();
        let before = FileStore.stamp(&file).unwrap();
        fs::write(&file, b"two, longer").unwrap();
        assert_ne!(FileStore.stamp(&file).unwrap(), before);
        assert_eq!(FileStore.stamp(&dir.join("none.md")).unwrap(), None);
    }
}
