//! Chạy `git status` ở nền và đọc kết quả. Không phải repo, hoặc máy không có git, thì không có thay đổi nào.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use editor::{GitChange, parse_porcelain};

/// Đọc thay đổi của mọi file nằm trong `root` (kể cả file trong thư mục con, không kể file ngoài `root`).
/// Đường dẫn trả về là `root` ghép với tên tương đối. Lỗi bất kỳ thì trả về rỗng.
pub fn read(root: &Path) -> BTreeMap<PathBuf, GitChange> {
    let Some(prefix) = git(root, &["rev-parse", "--show-prefix"]) else {
        return BTreeMap::new();
    };
    let Some(status) = git(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all"]) else {
        return BTreeMap::new();
    };
    // `--show-prefix` là đường từ gốc repo tới `root`, có dấu / cuối và xuống dòng. Porcelain trả đường từ gốc repo.
    let prefix = String::from_utf8_lossy(&prefix);
    let prefix = Path::new(prefix.trim_end_matches('\n'));
    parse_porcelain(&status)
        .into_iter()
        .filter_map(|(from_top, change)| {
            let inside = from_top.strip_prefix(prefix).ok()?;
            Some((root.join(inside), change))
        })
        .collect()
}

/// Chạy một lệnh git chỉ đọc ở `root`. Trả về stdout nếu thành công.
fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        // Không chạy hook fsmonitor của repo (có thể là chương trình tùy ý).
        .args(["-c", "core.fsmonitor=false", "-C"])
        .arg(root)
        .args(args)
        // Không ghi khóa index khi chỉ đọc trạng thái.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

/// Đọc git ở luồng nền. Gọi `request` khi cần đọc lại, gọi `poll` mỗi khung để lấy kết quả.
#[derive(Default)]
pub struct Watch {
    pending: Option<Receiver<BTreeMap<PathBuf, GitChange>>>,
    /// Kết quả gần nhất.
    pub changes: BTreeMap<PathBuf, GitChange>,
}

impl Watch {
    /// Bắt đầu đọc `root` ở nền. Yêu cầu cũ (nếu còn đang chạy) bị bỏ, kết quả của nó sẽ không được dùng.
    pub fn request(&mut self, root: &Path) {
        let (tx, rx) = mpsc::channel();
        let root = root.to_path_buf();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(read(&root));
        });
    }

    /// Lấy kết quả nếu đã có. Trả về `true` khi `changes` vừa được cập nhật.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(changes) => {
                self.changes = changes;
                self.pending = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::*;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    /// Thư mục tạm riêng cho mỗi test.
    fn scratch(tag: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("yisus-git-{}-{n}-{tag}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn run(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// Repo có một file đã commit là `base.txt`.
    fn repo(tag: &str) -> PathBuf {
        let dir = scratch(tag);
        run(&dir, &["init", "-q"]);
        fs::write(dir.join("base.txt"), "base\n").unwrap();
        run(&dir, &["add", "base.txt"]);
        run(&dir, &["commit", "-q", "-m", "base"]);
        dir
    }

    #[test]
    fn modified_new_renamed_and_names_with_spaces_or_vietnamese_are_found() {
        let dir = repo("kinds");
        fs::write(dir.join("base.txt"), "changed\n").unwrap();
        fs::write(dir.join("mới.md"), "x").unwrap();
        fs::create_dir(dir.join("thư mục")).unwrap();
        fs::write(dir.join("thư mục").join("tệp có dấu cách.rs"), "x").unwrap();
        fs::write(dir.join("staged.rs"), "x").unwrap();
        run(&dir, &["add", "staged.rs"]);
        run(&dir, &["mv", "base.txt", "renamed.txt"]);

        let changes = read(&dir);
        assert_eq!(changes.get(&dir.join("renamed.txt")), Some(&GitChange::Modified));
        assert_eq!(changes.get(&dir.join("mới.md")), Some(&GitChange::Added));
        assert_eq!(changes.get(&dir.join("thư mục").join("tệp có dấu cách.rs")), Some(&GitChange::Added));
        assert_eq!(changes.get(&dir.join("staged.rs")), Some(&GitChange::Added));
        assert!(!changes.contains_key(&dir.join("base.txt")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_subfolder_root_sees_only_its_own_files_under_their_absolute_paths() {
        let dir = repo("subfolder");
        fs::create_dir(dir.join("sub")).unwrap();
        fs::write(dir.join("sub").join("inside.rs"), "x").unwrap();
        fs::write(dir.join("outside.rs"), "x").unwrap();
        fs::write(dir.join("base.txt"), "changed\n").unwrap();

        let changes = read(&dir.join("sub"));
        assert_eq!(changes.len(), 1);
        assert_eq!(changes.get(&dir.join("sub").join("inside.rs")), Some(&GitChange::Added));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_that_is_not_a_repo_has_no_changes() {
        let dir = scratch("plain");
        fs::write(dir.join("a.txt"), "x").unwrap();
        assert!(read(&dir).is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_repo_fsmonitor_hook_is_never_run() {
        let dir = repo("fsmonitor");
        let marker = dir.join("hook-ran");
        let script = dir.join("hook.sh");
        fs::write(&script, format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        run(&dir, &["config", "core.fsmonitor", &script.display().to_string()]);
        fs::write(dir.join("base.txt"), "changed\n").unwrap();

        let _ = read(&dir);
        assert!(!marker.exists(), "git không được chạy hook fsmonitor");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_background_watch_delivers_the_result_once() {
        let dir = repo("watch");
        fs::write(dir.join("base.txt"), "changed\n").unwrap();
        let mut watch = Watch::default();
        assert!(!watch.poll());
        watch.request(&dir);
        let started = Instant::now();
        while !watch.poll() {
            assert!(started.elapsed() < Duration::from_secs(20), "không có kết quả nền");
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(watch.changes, read(&dir));
        assert!(!watch.poll(), "kết quả chỉ báo một lần");
        fs::remove_dir_all(&dir).unwrap();
    }
}
