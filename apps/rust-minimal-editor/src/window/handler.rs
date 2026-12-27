//! Đổi sự kiện bàn phím, clipboard và bộ gõ của egui thành tổ hợp phím và `Input`.
//! Không biết tổ hợp nào làm gì: việc đó do người nhận (`Sink`) trả lời.

use eframe::egui::{Event, ImeEvent, Key, Modifiers};

use super::domain::{Chord, Input, Motion};

/// Nơi nhận phím. Được gọi lần lượt từng sự kiện, vì một lệnh có thể đổi cách hiểu phím kế tiếp.
pub trait Sink {
    /// Chữ bộ gõ đang soạn, chưa vào văn bản.
    fn preedit_mut(&mut self) -> &mut String;
    /// Tổ hợp này có được dùng làm lệnh không (đã gán, hoặc đang gán phím).
    fn takes(&self, chord: &Chord) -> bool;
    fn chord(&mut self, chord: Chord);
    fn input(&mut self, input: Input);
}

pub fn handle(events: Vec<Event>, sink: &mut dyn Sink) {
    // Alt+phím vẫn sinh `Text`, phải bỏ ký tự đó khi phím vừa được dùng làm lệnh.
    let mut swallow_text = false;
    for event in events {
        match event {
            Event::Key { key, pressed: true, modifiers, .. } => {
                swallow_text = modifiers.alt;
                if !sink.preedit_mut().is_empty() {
                    continue;
                }
                match chord_of(key, modifiers).filter(|chord| sink.takes(chord)) {
                    Some(chord) => {
                        swallow_text = true;
                        sink.chord(chord);
                    }
                    None => {
                        if let Some(input) = editing_input(key, modifiers) {
                            sink.input(input);
                        }
                    }
                }
            }
            // egui đổi Ctrl+C và Ctrl+X thành sự kiện riêng, vẫn tra qua bảng phím.
            Event::Copy => sink.chord(Chord::ctrl("c")),
            Event::Cut => sink.chord(Chord::ctrl("x")),
            Event::Paste(text) => sink.input(Input::Paste(text)),
            Event::Text(text) if !swallow_text => sink.input(Input::Text(text)),
            Event::Ime(ImeEvent::Preedit { text, .. }) => *sink.preedit_mut() = text,
            Event::Ime(ImeEvent::Commit(text)) => {
                sink.preedit_mut().clear();
                sink.input(Input::Text(text));
            }
            _ => {}
        }
    }
}

/// Chỉ phím kèm Ctrl hoặc Alt, và phím chức năng, mới là tổ hợp.
pub fn chord_of(key: Key, modifiers: Modifiers) -> Option<Chord> {
    let name = match key {
        Key::Comma => ",",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Backtick => "`",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        // egui gọi các phím này là "Up", "Down"..., còn bảng phím ghi "arrowup".
        Key::ArrowUp => "arrowup",
        Key::ArrowDown => "arrowdown",
        Key::ArrowLeft => "arrowleft",
        Key::ArrowRight => "arrowright",
        other => other.name(),
    }
    .to_lowercase();
    let function_key = name.len() > 1 && name.starts_with('f') && name[1..].parse::<u8>().is_ok();
    (modifiers.ctrl || modifiers.alt || function_key).then_some(Chord {
        ctrl: modifiers.ctrl,
        alt: modifiers.alt,
        shift: modifiers.shift,
        key: name,
    })
}

/// Phím soạn thảo cố định, không đổi được qua cấu hình.
fn editing_input(key: Key, modifiers: Modifiers) -> Option<Input> {
    if modifiers.alt {
        return None;
    }
    let motion = |motion| Some(Input::Move { motion, extend: modifiers.shift });
    if modifiers.ctrl {
        return match key {
            Key::ArrowLeft => motion(Motion::WordLeft),
            Key::ArrowRight => motion(Motion::WordRight),
            _ => None,
        };
    }
    match key {
        Key::Enter => Some(Input::Enter),
        Key::Tab => Some(Input::Tab),
        Key::Backspace => Some(Input::Backspace),
        Key::Delete => Some(Input::Delete),
        Key::Escape => Some(Input::Escape),
        Key::ArrowLeft => motion(Motion::Left),
        Key::ArrowRight => motion(Motion::Right),
        Key::ArrowUp => motion(Motion::Up),
        Key::ArrowDown => motion(Motion::Down),
        Key::Home => motion(Motion::Home),
        Key::End => motion(Motion::End),
        Key::PageUp => motion(Motion::PageUp),
        Key::PageDown => motion(Motion::PageDown),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egui_keys_become_chords() {
        let chord = |key: &str, ctrl, alt| Some(Chord { ctrl, alt, shift: false, key: key.into() });
        assert_eq!(chord_of(Key::Num1, Modifiers::ALT), chord("1", false, true));
        assert_eq!(chord_of(Key::S, Modifiers::CTRL), chord("s", true, false));
        assert_eq!(chord_of(Key::F2, Modifiers::NONE), chord("f2", false, false));
        assert_eq!(chord_of(Key::F, Modifiers::NONE), None);
    }

    #[test]
    fn ctrl_arrows_move_by_word_and_plain_arrows_by_character() {
        let move_by = |key, modifiers| editing_input(key, modifiers);
        assert_eq!(move_by(Key::ArrowLeft, Modifiers::CTRL), Some(Input::Move { motion: Motion::WordLeft, extend: false }));
        assert_eq!(move_by(Key::ArrowRight, Modifiers::CTRL | Modifiers::SHIFT), Some(Input::Move { motion: Motion::WordRight, extend: true }));
        assert_eq!(move_by(Key::ArrowLeft, Modifiers::NONE), Some(Input::Move { motion: Motion::Left, extend: false }));
        assert_eq!(move_by(Key::ArrowLeft, Modifiers::ALT), None);
    }
}
