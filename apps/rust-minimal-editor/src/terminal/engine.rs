//! Mở terminal ngoài tại một thư mục. Không qua shell: tên thư mục không bao giờ thành lệnh.

use crate::i18n::{t, tf};
use std::io;

use std::path::Path;
use std::process::{Command, Stdio};

/// Các chương trình thử theo thứ tự: cài đặt, `$TERMINAL`, rồi các terminal thường gặp.
pub fn candidates(preferred: &str, env_terminal: Option<&str>) -> Vec<String> {
    let mut list = Vec::new();
    for value in [Some(preferred), env_terminal].into_iter().flatten() {
        let value = value.trim();
        if !value.is_empty() {
            list.push(value.to_string());
        }
    }
    list.extend(["kitty", "xfce4-terminal", "x-terminal-emulator"].map(String::from));
    list
}

/// Mở terminal tại `dir`. Trả tên chương trình đã chạy.
pub fn open(preferred: &str, dir: &Path) -> Result<String, String> {
    let env_terminal = std::env::var("TERMINAL").ok();
    for program in candidates(preferred, env_terminal.as_deref()) {
        let spawned = Command::new(&program)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Ok(mut child) => {
                // Chờ trong luồng riêng để tiến trình con không thành zombie.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(program);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(tf("terminal.failed", &[&program, &error.to_string()])),
        }
    }
    Err(t("terminal.not_found").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_then_env_then_known_terminals() {
        assert_eq!(candidates("foot", Some("alacritty")), ["foot", "alacritty", "kitty", "xfce4-terminal", "x-terminal-emulator"]);
    }

    #[test]
    fn blank_values_are_skipped() {
        assert_eq!(candidates("  ", Some("")), ["kitty", "xfce4-terminal", "x-terminal-emulator"]);
    }
}
