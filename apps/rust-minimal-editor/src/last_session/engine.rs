//! Ghi và đọc `session.txt` trong thư mục trạng thái. Mỗi dòng một đường dẫn: dòng đầu là thư mục
//! gốc, dòng hai là file của tab đang chọn (trống nếu tab đó chưa có tên), còn lại là file các tab.
//! Chỉ lưu đường dẫn, không lưu chữ.

use std::io;
use std::path::{Path, PathBuf};

use editor::DocumentStore;

use crate::document::engine::FileStore;

const FILE: &str = "session.txt";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub root: PathBuf,
    pub active: Option<PathBuf>,
    pub files: Vec<PathBuf>,
}

/// Không có file, đọc lỗi hoặc thư mục gốc không còn thì `None`. File đã mất thì bỏ.
pub fn load(dir: &Path) -> Option<Snapshot> {
    let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
    let mut lines = text.lines();
    let root = PathBuf::from(lines.next()?);
    if !root.is_dir() {
        return None;
    }
    let active = lines.next().filter(|line| !line.is_empty()).map(PathBuf::from);
    let files = lines.map(PathBuf::from).filter(|file| file.is_file()).collect();
    Some(Snapshot { root, active, files })
}

/// Ghi nguyên tử. Đường dẫn có xuống dòng không lưu được trong một dòng nên bỏ.
pub fn save(dir: &Path, snapshot: &Snapshot) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let line = |path: &Path| Some(path.to_string_lossy().into_owned()).filter(|text| !text.contains('\n'));
    let mut lines = vec![
        line(&snapshot.root).unwrap_or_default(),
        snapshot.active.as_deref().and_then(line).unwrap_or_default(),
    ];
    lines.extend(snapshot.files.iter().filter_map(|file| line(file)));
    FileStore
        .write(&dir.join(FILE), (lines.join("\n") + "\n").as_bytes())
        .map(|_| ())
        .map_err(|error| io::Error::other(format!("{error:?}")))
}
