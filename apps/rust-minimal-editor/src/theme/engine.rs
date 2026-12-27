//! Danh sách font và file font theo họ, dùng `fc-list` và `fc-match` của hệ thống.
//! Thiếu các lệnh này thì trả rỗng và app dùng font đi kèm.

use std::path::PathBuf;
use std::process::Command;

/// Các họ font đơn cách, đã sắp và bỏ trùng.
pub fn monospace_families() -> Vec<String> {
    let Ok(output) = Command::new("fc-list").args([":spacing=mono", "family"]).output() else {
        return Vec::new();
    };
    let mut families: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .flat_map(|line| line.split(','))
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    families.sort_by_key(|name| name.to_lowercase());
    families.dedup();
    families
}

/// File font của một họ, đậm hoặc thường. `None` nếu họ không có trên máy.
/// `fc-match` luôn trả một font nên phải kiểm tra họ trả về có đúng họ đã hỏi không.
pub fn font_file(family: &str, bold: bool) -> Option<PathBuf> {
    let weight = if bold { "bold" } else { "regular" };
    let output = Command::new("fc-match")
        .args(["-f", "%{family}\t%{file}", &format!("{family}:weight={weight}")])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let (names, file) = text.trim().split_once('\t')?;
    let matched = names.split(',').any(|name| name.trim().eq_ignore_ascii_case(family.trim()));
    let path = PathBuf::from(file);
    (matched && path.is_file()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_family_is_not_replaced_by_a_fallback() {
        assert!(font_file("Không Có Họ Này 123", false).is_none());
    }
}
