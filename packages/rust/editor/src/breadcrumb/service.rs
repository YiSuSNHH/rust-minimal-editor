//! Đường dẫn hiển thị ở footer: tên thư mục gốc rồi tới các thư mục con và file.

use std::path::Path;

/// Các đoạn của `file` tính từ `root`. Không nằm dưới `root` thì lấy đường dẫn đầy đủ.
pub fn parts(root: &Path, file: &Path) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(root_name) = root.file_name() {
        parts.push(root_name.to_string_lossy().into_owned());
    }
    let relative = file.strip_prefix(root).unwrap_or(file);
    parts.extend(relative.components().map(|part| part.as_os_str().to_string_lossy().into_owned()));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_the_root_and_ends_at_the_file() {
        assert_eq!(parts(Path::new("/w/yisus-os"), Path::new("/w/yisus-os/docs/README.md")), ["yisus-os", "docs", "README.md"]);
    }

    #[test]
    fn a_file_outside_the_root_keeps_its_full_path() {
        // Như hành vi cũ: thành phần gốc "/" được giữ nguyên.
        assert_eq!(parts(Path::new("/w/a"), Path::new("/x/b.md")), ["a", "/", "x", "b.md"]);
    }
}
