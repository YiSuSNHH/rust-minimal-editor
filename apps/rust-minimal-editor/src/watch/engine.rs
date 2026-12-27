//! Theo dõi các file đang mở bằng inotify (thư viện `notify`).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use editor::{ChangeSource, StoreError};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

#[derive(Default)]
struct Shared {
    /// Đường dẫn mà hệ điều hành sẽ báo → file đang mở. Một symlink có hai đường dẫn.
    targets: BTreeMap<PathBuf, PathBuf>,
    pending: BTreeSet<PathBuf>,
}

pub struct FileWatcher {
    watcher: RecommendedWatcher,
    shared: Arc<Mutex<Shared>>,
    files: Vec<PathBuf>,
    /// Theo dõi thư mục cha, không theo dõi file: nvim có thể thay file bằng file mới.
    dirs: BTreeSet<PathBuf>,
}

impl FileWatcher {
    /// `wake` chạy trên luồng của `notify` mỗi khi một file đang mở được báo.
    pub fn new(wake: impl Fn() + Send + 'static) -> Result<Self, StoreError> {
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let seen = Arc::clone(&shared);
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let Ok(event) = event else {
                return;
            };
            // Chính việc đọc lại file cũng sinh sự kiện "truy cập". Bỏ để không lặp vô hạn.
            if event.kind.is_access() {
                return;
            }
            let Ok(mut shared) = seen.lock() else {
                return;
            };
            let hits: Vec<PathBuf> = event.paths.iter().filter_map(|path| shared.targets.get(path).cloned()).collect();
            if !hits.is_empty() {
                shared.pending.extend(hits);
                drop(shared);
                wake();
            }
        })
        .map_err(store_error)?;
        Ok(Self { watcher, shared, files: Vec::new(), dirs: BTreeSet::new() })
    }
}

fn store_error(error: notify::Error) -> StoreError {
    StoreError::Io(io::Error::other(error))
}

impl ChangeSource for FileWatcher {
    fn follow(&mut self, files: &[PathBuf]) -> Result<(), StoreError> {
        if self.files == files {
            return Ok(());
        }
        let mut targets = BTreeMap::new();
        for file in files {
            targets.insert(file.clone(), file.clone());
            if let Ok(real) = file.canonicalize() {
                targets.insert(real, file.clone());
            }
        }
        let wanted: BTreeSet<PathBuf> =
            targets.keys().filter_map(|path| path.parent().map(Path::to_path_buf)).collect();
        if let Ok(mut shared) = self.shared.lock() {
            shared.pending.extend(files.iter().filter(|file| !self.files.contains(file)).cloned());
            shared.targets = targets;
        }
        self.files = files.to_vec();
        for dir in self.dirs.difference(&wanted) {
            // Thư mục đã bị xóa thì hệ điều hành đã bỏ theo dõi từ trước.
            let _ = self.watcher.unwatch(dir);
        }
        let mut watched: BTreeSet<PathBuf> = self.dirs.intersection(&wanted).cloned().collect();
        let mut failure = None;
        for dir in wanted.difference(&self.dirs) {
            match self.watcher.watch(dir, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    watched.insert(dir.clone());
                }
                Err(error) => failure = Some(store_error(error)),
            }
        }
        self.dirs = watched;
        failure.map_or(Ok(()), Err)
    }

    fn drain(&mut self) -> Vec<PathBuf> {
        self.shared.lock().map(|mut shared| std::mem::take(&mut shared.pending).into_iter().collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn reports_a_followed_file_that_was_replaced_and_ignores_reads_and_others() {
        let dir = std::env::temp_dir().join(format!("yisus-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, other, new) = (dir.join("a.txt"), dir.join("b.txt"), dir.join("a.new"));
        std::fs::write(&file, "1").unwrap();
        let (woke, wakes) = mpsc::channel();
        let mut watcher = FileWatcher::new(move || {
            let _ = woke.send(());
        })
        .unwrap();
        watcher.follow(std::slice::from_ref(&file)).unwrap();
        assert_eq!(watcher.drain(), vec![file.clone()], "file mới theo dõi được báo một lần");

        std::fs::read(&file).unwrap();
        std::fs::write(&other, "x").unwrap();
        assert!(wakes.recv_timeout(Duration::from_millis(200)).is_err());

        // Kiểu lưu của nvim: ghi file mới rồi đổi tên đè lên.
        std::fs::write(&new, "2").unwrap();
        std::fs::rename(&new, &file).unwrap();
        wakes.recv_timeout(Duration::from_secs(5)).expect("phải được báo");
        assert_eq!(watcher.drain(), vec![file]);
    }
}
