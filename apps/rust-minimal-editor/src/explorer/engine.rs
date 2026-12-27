//! Tạo mục trên đĩa và chuyển vào thùng rác của desktop bằng `gio`.

use crate::i18n::tf;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use editor::{FolderEditor, StoreError};

pub struct Disk;

fn parent(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), fs::create_dir_all)
}

impl FolderEditor for Disk {
    fn create_file(&self, path: &Path) -> Result<(), StoreError> {
        parent(path)?;
        OpenOptions::new().write(true).create_new(true).open(path)?;
        Ok(())
    }

    fn create_dir(&self, path: &Path) -> Result<(), StoreError> {
        parent(path)?;
        Ok(fs::create_dir(path)?)
    }

    fn trash(&self, path: &Path) -> Result<(), StoreError> {
        let run = Command::new("gio").arg("trash").arg("--").arg(path).stdin(Stdio::null()).output();
        let output = run.map_err(|error| io::Error::other(tf("explorer.gio_failed", &[&error.to_string()])))?;
        if output.status.success() {
            return Ok(());
        }
        Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_string()).into())
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), StoreError> {
        Self::rename_checked(from, to)
    }
}

impl Disk {
    /// Đổi đường dẫn. Đích đã có mục thì lỗi, vì `rename` của hệ điều hành sẽ ghi đè file.
    /// Kiểm tra rồi mới đổi nên có một khoảng hở rất nhỏ nếu đích được tạo cùng lúc.
    pub fn rename_checked(from: &Path, to: &Path) -> Result<(), StoreError> {
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        Ok(fs::rename(from, to)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_never_overwrites_an_existing_target() {
        let dir = std::env::temp_dir().join(format!("yisus-move-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("b")).unwrap();
        let from = dir.join("a.md");
        fs::write(&from, "mới").unwrap();
        fs::write(dir.join("b/a.md"), "cũ").unwrap();
        let taken = Disk.rename(&from, &dir.join("b/a.md"));
        assert!(matches!(taken, Err(StoreError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read_to_string(dir.join("b/a.md")).unwrap(), "cũ");
        assert!(from.exists());
        Disk.rename(&from, &dir.join("b/c.md")).unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read_to_string(dir.join("b/c.md")).unwrap(), "mới");
    }

    #[test]
    fn creating_makes_parents_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("yisus-create-{}", std::process::id()));
        let file = dir.join("x/y.md");
        Disk.create_file(&file).unwrap();
        fs::write(&file, "giữ").unwrap();
        for result in [Disk.create_file(&file), Disk.create_dir(&file)] {
            assert!(matches!(result, Err(StoreError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists));
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), "giữ");
    }
}
