//! Trang mở đầu: hiện khi chỗ trống (chưa có file nào), thay cho một văn bản rỗng (ADR 0020).

mod view;

pub use view::show;

#[cfg(test)]
mod tests {
    use crate::testing::{App, text_at};

    #[test]
    fn a_blank_place_shows_the_start_page_and_a_file_hides_it() {
        let mut app = App::folder("start-page");
        let shown = app.draw(Vec::new());
        assert!(text_at(&shown, "Untitled").is_none());
        assert!(text_at(&shown, crate::brand::NAME).is_some());
        app.command("file.untitled");
        let shown = app.draw(Vec::new());
        assert!(text_at(&shown, crate::brand::NAME).is_none(), "tab Untitled có văn bản thì không còn trang mở đầu");
    }
}
