//! Hỏi lệnh `php` trên máy các hàm và class có sẵn, để gợi ý khi gõ (ADR 0027). Không chạy mã của project,
//! nên làm được cả khi thư mục chưa được tin.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

use editor::Names;
use serde_json::Value;

use super::engine::{Wake, search_path};

const LIST: &str = "echo json_encode([get_defined_functions()['internal'], \
    array_merge(get_declared_classes(), get_declared_interfaces())]);";

fn read(output: &[u8]) -> Option<Names> {
    let list: Value = serde_json::from_slice(output).ok()?;
    let names = |at: usize| {
        list[at].as_array().into_iter().flatten().filter_map(|name| name.as_str().map(str::to_string)).collect()
    };
    Some(Names { functions: names(0), classes: names(1) })
}

/// Hỏi ở luồng nền, kết quả tới qua kênh. Không có `php` thì kênh đóng mà không có gì.
pub fn load(wake: Wake) -> Receiver<Names> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let php = search_path().into_iter().map(|dir| dir.join("php")).find(|file| file.is_file())?;
        // Đứng ở `/` để không đọc phải cấu hình trong thư mục đang mở.
        let output = Command::new(php)
            .args(["-r", LIST])
            .current_dir(Path::new("/"))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        sender.send(read(&output.stdout)?).ok()?;
        wake();
        Some(())
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_of_php_is_read_and_garbage_is_ignored() {
        let names = read(br#"[["ltrim"],["PDO","A\\B"]]"#).unwrap();
        assert_eq!((names.functions, names.classes), (vec!["ltrim".to_string()], vec!["PDO".to_string(), "A\\B".into()]));
        assert!(read(b"Warning: x").is_none());
        assert_eq!(read(b"{}"), Some(Names::default()));
    }
}
