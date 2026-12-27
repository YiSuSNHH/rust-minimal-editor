//! Một file đang mở: văn bản, đường dẫn và dấu vết để phát hiện xung đột khi lưu.

use std::path::{Path, PathBuf};

use crate::document::domain::text::Document;
use crate::engine::{DocumentStore, Stamp, StoreError, Writing};
use crate::file_view::domain::is_picture;

#[derive(Debug)]
pub enum EditorError {
    /// Chưa có đường dẫn, cần hỏi tên trước khi lưu.
    NoPath,
    /// File đã bị chương trình khác đổi sau khi mở, hoặc đã tồn tại khi lưu tên mới.
    Conflict,
    /// Nội dung không phải UTF-8, từ chối mở.
    NotUtf8,
    /// File chỉ đọc: không lưu, kể cả lưu thành tên khác.
    ReadOnly,
    Store(StoreError),
}

impl From<StoreError> for EditorError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// Văn bản từ mức này trở lên thì tự lưu ở luồng riêng. Nhỏ hơn thì ghi ngay.
const BACKGROUND: usize = 256 * 1024;

/// Lần ghi nền đang chạy, và trạng thái văn bản lúc bắt đầu.
#[derive(Debug)]
struct Saving {
    job: Box<dyn Writing>,
    point: Option<u64>,
    revision: u64,
}

#[derive(Debug)]
pub struct Editor {
    document: Document,
    path: Option<PathBuf>,
    stamp: Option<Stamp>,
    /// File ảnh: `document` rỗng và không bao giờ được ghi xuống đĩa, kể cả khi `force`.
    picture: bool,
    saving: Option<Saving>,
    /// Văn bản vừa ghi và phiên bản của nó, để cất lịch sử không phải dựng lại.
    written: Option<(u64, String)>,
}

impl Editor {
    /// Buffer mới chưa có tên.
    pub fn untitled() -> Self {
        Self { document: Document::default(), path: None, stamp: None, picture: false, saving: None, written: None }
    }

    /// Mở file. Nếu file chưa có thì mở buffer rỗng gắn sẵn đường dẫn.
    /// Dấu vết lấy trước khi đọc, nên thay đổi trong lúc đọc sẽ bị phát hiện khi lưu.
    pub fn open<S: DocumentStore>(store: &S, path: &Path) -> Result<Self, EditorError> {
        let stamp = store.stamp(path)?;
        let mut picture = false;
        let document = match stamp {
            None => Document::default(),
            Some(_) => match String::from_utf8(store.read(path)?) {
                Ok(text) => Document::parse(&text),
                Err(_) if is_picture(path) => {
                    picture = true;
                    Document::default()
                }
                Err(_) => return Err(EditorError::NotUtf8),
            },
        };
        Ok(Self { document, path: Some(path.to_path_buf()), stamp, picture, saving: None, written: None })
    }

    /// Đang mở một ảnh, không có văn bản để sửa hay lưu.
    pub fn is_picture(&self) -> bool {
        self.picture
    }

    /// Dấu vết của file lúc đọc hoặc lưu gần nhất. Đổi nghĩa là nội dung trên đĩa đã đổi.
    pub fn stamp(&self) -> Option<&Stamp> {
        self.stamp.as_ref()
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// File, hoặc thư mục chứa nó, vừa chuyển từ `from` sang `to`: giữ chữ và trỏ sang chỗ mới.
    pub fn follow_move(&mut self, from: &Path, to: &Path) {
        // File đã rời chỗ cũ thì lần ghi nền tự bỏ; lần lưu sau ghi vào chỗ mới.
        let _ = self.finish_saving(true);
        let Some(rest) = self.path.as_deref().and_then(|path| path.strip_prefix(from).ok()) else {
            return;
        };
        self.path = Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) });
    }

    /// Đọc lại file nếu nó đã đổi trên đĩa và buffer không có gì chưa lưu. Trả `true` khi văn bản
    /// đổi. File bị xóa thì giữ nguyên buffer.
    pub fn reload_if_changed<S: DocumentStore + ?Sized>(&mut self, store: &S) -> Result<bool, EditorError> {
        let _ = self.finish_saving(true);
        let Some(path) = self.path.as_deref() else {
            return Ok(false);
        };
        if self.document.is_modified() {
            return Ok(false);
        }
        let stamp = store.stamp(path)?;
        if stamp.is_none() || stamp == self.stamp {
            return Ok(false);
        }
        if self.picture {
            self.stamp = stamp;
            return Ok(true);
        }
        let bytes = store.read(path)?;
        let text = String::from_utf8(bytes).map_err(|_| EditorError::NotUtf8)?;
        let changed = self.document.to_text() != text;
        if changed {
            self.document.reload(&text);
        }
        self.stamp = stamp;
        Ok(changed)
    }

    /// Lưu vào đường dẫn hiện tại. Nếu file đã đổi thì trả `Conflict`, trừ khi `force`.
    pub fn save<S: DocumentStore>(&mut self, store: &S, force: bool) -> Result<(), EditorError> {
        if self.picture || self.document.is_read_only() {
            return Err(EditorError::ReadOnly);
        }
        let path = self.path.clone().ok_or(EditorError::NoPath)?;
        // Lỗi của lần ghi nền sẽ gặp lại ngay ở lần ghi này.
        let _ = self.finish_saving(true);
        if !force && store.stamp(&path)? != self.stamp {
            return Err(EditorError::Conflict);
        }
        let stamp = store.write(&path, self.document.to_text().as_bytes())?;
        self.stamp = Some(stamp);
        self.document.mark_saved();
        Ok(())
    }

    /// Lưu cho tự động lưu: văn bản lớn thì ghi ở luồng khác, kết quả lấy bằng `finish_saving`.
    pub fn save_later<S: DocumentStore>(&mut self, store: &S) -> Result<(), EditorError> {
        let path = self.path.clone().ok_or(EditorError::NoPath)?;
        if self.saving.is_some() || self.picture || self.document.is_read_only() {
            return Ok(());
        }
        let text = self.document.to_text();
        if text.len() < BACKGROUND {
            return self.save(store, false);
        }
        if store.stamp(&path)? != self.stamp {
            return Err(EditorError::Conflict);
        }
        match store.write_later(&path, text, self.stamp.clone()) {
            Ok(job) => {
                let point = self.document.save_point();
                self.saving = Some(Saving { job, point, revision: self.document.revision() });
                Ok(())
            }
            Err(_) => self.save(store, false),
        }
    }

    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Nhận kết quả của lần ghi nền nếu đã xong. `wait`: chờ tới khi xong.
    pub fn finish_saving(&mut self, wait: bool) -> Result<(), EditorError> {
        let Some(done) = self.saving.as_mut().and_then(|saving| saving.job.finish(wait)) else {
            return Ok(());
        };
        let Some(Saving { point, revision, .. }) = self.saving.take() else {
            return Ok(());
        };
        let stamp = done.stamp?.ok_or(EditorError::Conflict)?;
        self.stamp = Some(stamp);
        self.document.mark_saved_at(point);
        self.written = Some((revision, done.text));
        Ok(())
    }

    /// Văn bản đã lưu, dùng lại bản vừa ghi nền nếu văn bản chưa đổi từ đó.
    pub fn take_saved_text(&mut self) -> String {
        match self.written.take() {
            Some((revision, text)) if revision == self.document.revision() => text,
            _ => self.document.to_text(),
        }
    }

    /// Đặt tên cho buffer chưa có tên rồi lưu. File đã tồn tại thì trả `Conflict`, trừ khi `force`.
    pub fn save_as<S: DocumentStore>(
        &mut self,
        store: &S,
        path: PathBuf,
        force: bool,
    ) -> Result<(), EditorError> {
        if self.picture || self.document.is_read_only() {
            return Err(EditorError::ReadOnly);
        }
        let _ = self.finish_saving(true);
        let previous_path = self.path.replace(path);
        let previous_stamp = self.stamp.take();
        let result = self.save(store, force);
        if result.is_err() {
            self.path = previous_path;
            self.stamp = previous_stamp;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::io;

    /// Store trong bộ nhớ, dùng để kiểm tra quy tắc xung đột mà không đụng đĩa.
    #[derive(Default)]
    struct MemStore {
        files: RefCell<HashMap<PathBuf, (Vec<u8>, u64)>>,
        version: RefCell<u64>,
    }

    impl MemStore {
        fn put(&self, path: &str, bytes: &[u8]) {
            let mut version = self.version.borrow_mut();
            *version += 1;
            self.files.borrow_mut().insert(PathBuf::from(path), (bytes.to_vec(), *version));
        }

        fn get(&self, path: &str) -> Option<Vec<u8>> {
            self.files.borrow().get(Path::new(path)).map(|(bytes, _)| bytes.clone())
        }

        fn stamp_of(&self, path: &Path) -> Option<Stamp> {
            self.files.borrow().get(path).map(|(bytes, version)| Stamp {
                device: 1,
                inode: *version,
                len: bytes.len() as u64,
                modified: (0, 0),
            })
        }
    }

    impl DocumentStore for MemStore {
        fn stamp(&self, path: &Path) -> Result<Option<Stamp>, StoreError> {
            Ok(self.stamp_of(path))
        }

        fn read(&self, path: &Path) -> Result<Vec<u8>, StoreError> {
            self.files
                .borrow()
                .get(path)
                .map(|(bytes, _)| bytes.clone())
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound).into())
        }

        fn write(&self, path: &Path, bytes: &[u8]) -> Result<Stamp, StoreError> {
            self.put(&path.to_string_lossy(), bytes);
            Ok(self.stamp_of(path).expect("just written"))
        }
    }

    #[test]
    fn open_save_roundtrip_keeps_bytes() {
        let store = MemStore::default();
        store.put("note.md", b"# Tieu de\r\nnoi dung\r\n");
        let mut editor = Editor::open(&store, Path::new("note.md")).unwrap();
        editor.document_mut().move_end();
        editor.document_mut().insert_char('!');
        editor.save(&store, false).unwrap();
        assert_eq!(store.get("note.md").unwrap(), b"# Tieu de!\r\nnoi dung\r\n".to_vec());
    }

    #[test]
    fn rejects_non_utf8() {
        let store = MemStore::default();
        store.put("bin", &[0xff, 0xfe, b'a']);
        assert!(matches!(Editor::open(&store, Path::new("bin")), Err(EditorError::NotUtf8)));
    }

    #[test]
    fn detects_external_change_until_forced() {
        let store = MemStore::default();
        store.put("a.txt", b"v1\n");
        let mut editor = Editor::open(&store, Path::new("a.txt")).unwrap();
        editor.document_mut().insert_char('x');
        store.put("a.txt", b"other\n");
        assert!(matches!(editor.save(&store, false), Err(EditorError::Conflict)));
        assert_eq!(store.get("a.txt").unwrap(), b"other\n".to_vec());
        editor.save(&store, true).unwrap();
        assert_eq!(store.get("a.txt").unwrap(), b"xv1\n".to_vec());
        assert!(!editor.document().is_modified());
    }

    #[test]
    fn untitled_needs_name_and_refuses_existing_file() {
        let store = MemStore::default();
        store.put("taken.md", b"x");
        let mut editor = Editor::untitled();
        editor.document_mut().insert_char('a');
        assert!(matches!(editor.save(&store, false), Err(EditorError::NoPath)));
        assert!(matches!(
            editor.save_as(&store, PathBuf::from("taken.md"), false),
            Err(EditorError::Conflict)
        ));
        editor.save_as(&store, PathBuf::from("new.md"), false).unwrap();
        assert_eq!(store.get("new.md").unwrap(), b"a".to_vec());
    }

    #[test]
    fn a_picture_opens_without_text_and_is_never_written_back() {
        let bytes = [0x89, b'P', b'N', b'G', 0xff];
        let store = MemStore::default();
        store.put("a.PNG", &bytes);
        let mut editor = Editor::open(&store, Path::new("a.PNG")).unwrap();
        assert!(editor.is_picture());
        editor.document_mut().set_read_only(false);
        assert!(matches!(editor.save(&store, true), Err(EditorError::ReadOnly)));
        assert!(matches!(editor.save_as(&store, PathBuf::from("b.png"), true), Err(EditorError::ReadOnly)));
        assert_eq!(store.get("a.PNG").unwrap(), bytes);
        store.put("a.PNG", &[0xff, 0xfe]);
        assert!(editor.reload_if_changed(&store).unwrap(), "ảnh đổi trên đĩa thì báo để vẽ lại");
    }
}
