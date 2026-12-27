//! Việc làm được với cây thư mục: đọc lại, mở nhánh, chọn mục. Đĩa được truyền vào qua `&R`.

use std::path::{Component, Path, PathBuf};

use crate::engine::{DirectoryReader, FolderEditor, StoreError};
use crate::explorer::domain::Explorer;
use crate::notice::domain::Notice;

/// Đọc lại gốc và các nhánh đang mở. Gốc không đọc được thì giữ cây cũ và trả lỗi.
/// Nhánh con không đọc được thì đóng nhánh đó.
pub fn refresh<R: DirectoryReader>(reader: &R, root: &Path, explorer: &mut Explorer) -> Result<(), StoreError> {
    let mut listings = vec![(root.to_path_buf(), reader.read_dir(root)?)];
    let open: Vec<PathBuf> = explorer.expanded().map(Path::to_path_buf).collect();
    for dir in open {
        match reader.read_dir(&dir) {
            Ok(entries) => listings.push((dir, entries)),
            Err(_) => explorer.close(&dir),
        }
    }
    explorer.load(listings);
    Ok(())
}

pub fn expand<R: DirectoryReader>(reader: &R, explorer: &mut Explorer, dir: PathBuf) -> Result<(), StoreError> {
    let entries = reader.read_dir(&dir)?;
    explorer.open(dir, entries);
    Ok(())
}

/// Enter hoặc bấm vào dòng đang chọn: thư mục thì đóng mở, file thì trả đường dẫn để mở.
pub fn activate<R: DirectoryReader>(reader: &R, explorer: &mut Explorer) -> Result<Option<PathBuf>, StoreError> {
    let Some(row) = explorer.selected_row().cloned() else {
        return Ok(None);
    };
    if !row.is_dir {
        return Ok(Some(row.path));
    }
    if row.expanded {
        explorer.close(&row.path);
    } else {
        expand(reader, explorer, row.path)?;
    }
    Ok(None)
}

/// Mở mọi nhánh dẫn tới `path` rồi chọn nó.
pub fn reveal<R: DirectoryReader>(reader: &R, explorer: &mut Explorer, path: &Path) -> Result<(), StoreError> {
    let root = explorer.root().to_path_buf();
    let mut dirs: Vec<PathBuf> =
        path.ancestors().skip(1).take_while(|dir| *dir != root).map(Path::to_path_buf).collect();
    dirs.reverse();
    for dir in dirs {
        expand(reader, explorer, dir)?;
    }
    explorer.select_path(path);
    Ok(())
}

/// Tạo mục mới trong `parent`. `name` có thể kèm folder con, ví dụ `docs/a.md`.
pub fn create(folder: &dyn FolderEditor, parent: &Path, name: &str, is_dir: bool) -> Result<PathBuf, Notice> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Notice::NameMissing);
    }
    if !Path::new(name).components().all(|part| matches!(part, Component::Normal(_))) {
        return Err(Notice::NameInvalid);
    }
    let path = parent.join(name);
    let made = if is_dir { folder.create_dir(&path) } else { folder.create_file(&path) };
    match made {
        Ok(()) => Ok(path),
        Err(error) => Err(Notice::CreateFailed { name: name.into(), error }),
    }
}

/// Kéo `from` vào thư mục `dest_dir`. Trả về đường dẫn mới. Đã nằm sẵn trong `dest_dir` thì không làm gì.
pub fn move_into(folder: &dyn FolderEditor, from: &Path, dest_dir: &Path) -> Result<PathBuf, Notice> {
    let name = name_of(from);
    if from.parent() == Some(dest_dir) {
        return Ok(from.to_path_buf());
    }
    if dest_dir.starts_with(from) {
        return Err(Notice::MoveInside);
    }
    let Some(file_name) = from.file_name() else {
        return Err(Notice::NameInvalid);
    };
    let to = dest_dir.join(file_name);
    match folder.rename(from, &to) {
        Ok(()) => Ok(to),
        Err(StoreError::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(Notice::MoveTaken { name }),
        Err(error) => Err(Notice::MoveFailed { name, error }),
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// Mũi tên phải: mở thư mục đang chọn nếu còn đóng.
pub fn open_selected<R: DirectoryReader>(reader: &R, explorer: &mut Explorer) -> Result<(), StoreError> {
    let closed = explorer.selected_row().filter(|row| row.is_dir && !row.expanded).map(|row| row.path.clone());
    match closed {
        Some(dir) => expand(reader, explorer, dir),
        None => Ok(()),
    }
}

#[cfg(test)]
mod move_tests {
    use std::cell::RefCell;
    use std::io;

    use super::*;

    /// Ghi nhận các lần đổi tên. `taken` là đích đã có mục khác.
    #[derive(Default)]
    struct Fake {
        taken: Vec<PathBuf>,
        renames: RefCell<Vec<(PathBuf, PathBuf)>>,
        broken: bool,
    }

    impl FolderEditor for Fake {
        fn create_file(&self, _: &Path) -> Result<(), StoreError> {
            unreachable!()
        }
        fn create_dir(&self, _: &Path) -> Result<(), StoreError> {
            unreachable!()
        }
        fn trash(&self, _: &Path) -> Result<(), StoreError> {
            unreachable!()
        }
        fn rename(&self, from: &Path, to: &Path) -> Result<(), StoreError> {
            if self.broken {
                return Err(io::Error::other("đĩa lỗi").into());
            }
            if self.taken.iter().any(|path| path == to) {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
            }
            self.renames.borrow_mut().push((from.to_path_buf(), to.to_path_buf()));
            Ok(())
        }
    }

    #[test]
    fn a_file_moves_into_another_folder_and_keeps_its_name() {
        let fake = Fake::default();
        let to = move_into(&fake, Path::new("/p/a/x.md"), Path::new("/p/b")).unwrap();
        assert_eq!(to, PathBuf::from("/p/b/x.md"));
        assert_eq!(fake.renames.borrow().as_slice(), [(PathBuf::from("/p/a/x.md"), PathBuf::from("/p/b/x.md"))]);
    }

    #[test]
    fn dropping_into_its_own_folder_does_nothing() {
        let fake = Fake::default();
        let to = move_into(&fake, Path::new("/p/a/x.md"), Path::new("/p/a")).unwrap();
        assert_eq!(to, PathBuf::from("/p/a/x.md"));
        assert!(fake.renames.borrow().is_empty());
    }

    #[test]
    fn a_folder_cannot_go_inside_itself_or_its_children() {
        let fake = Fake::default();
        assert!(matches!(move_into(&fake, Path::new("/p/a"), Path::new("/p/a")), Err(Notice::MoveInside)));
        assert!(matches!(move_into(&fake, Path::new("/p/a"), Path::new("/p/a/b")), Err(Notice::MoveInside)));
        assert!(matches!(move_into(&fake, Path::new("/p/a"), Path::new("/p/a/b/c")), Err(Notice::MoveInside)));
        assert!(fake.renames.borrow().is_empty());
    }

    #[test]
    fn a_name_taken_at_the_target_is_refused_not_overwritten() {
        let fake = Fake { taken: vec![PathBuf::from("/p/b/x.md")], ..Fake::default() };
        assert!(matches!(move_into(&fake, Path::new("/p/a/x.md"), Path::new("/p/b")), Err(Notice::MoveTaken { .. })));
        assert!(fake.renames.borrow().is_empty());
    }

    #[test]
    fn a_disk_error_is_reported_with_the_name() {
        let fake = Fake { broken: true, ..Fake::default() };
        assert!(matches!(move_into(&fake, Path::new("/p/a/x.md"), Path::new("/p/b")), Err(Notice::MoveFailed { name, .. }) if name == "x.md"));
    }
}
