//! Ngôn ngữ đang dùng. Giữ theo luồng: UI chạy một luồng, test song song không lẫn nhau.

use std::cell::Cell;

use crate::domain::Language;

thread_local! {
    static CURRENT: Cell<Language> = const { Cell::new(Language::Vn) };
}

pub fn current() -> Language {
    CURRENT.with(Cell::get)
}

/// Đổi ngôn ngữ. Chữ được tra lại ở lần vẽ kế tiếp.
pub fn set(language: Language) {
    CURRENT.with(|cell| cell.set(language));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_is_the_default_and_a_change_stays_in_its_thread() {
        assert_eq!(current(), Language::Vn);
        set(Language::En);
        assert_eq!(current(), Language::En);
        assert_eq!(std::thread::spawn(current).join().unwrap(), Language::Vn);
    }
}
