//! Văn bản theo dòng, con trỏ theo ký tự, sửa và undo theo nhóm.
//!
//! Mọi thao tác sửa quy về hai nguyên thủy `insert_raw` và `delete_raw`.
//! Undo lưu lại chính các nguyên thủy đó, không chụp toàn bộ văn bản.

use super::history::{Change, History, Step};

/// Vị trí: `line` là chỉ số dòng, `col` là chỉ số ký tự (không phải byte).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

/// Kiểu xuống dòng của file. Giữ nguyên khi lưu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    Lf,
    Crlf,
}

/// Ký tự tổ hợp đi cùng ký tự gốc đứng trước: dấu tiếng Việt, biến thể emoji, ZWJ.
pub fn is_combining(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200C..=0x200D
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0100..=0xE01EF
    )
}

/// Ký tự thuộc một từ: chữ, số, `_` và dấu tổ hợp.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || is_combining(c)
}

/// Hướng di chuyển con trỏ. `PageUp` và `PageDown` kèm số dòng của một trang.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    /// Lùi tới đầu từ trước con trỏ (Ctrl+mũi tên trái).
    WordLeft,
    /// Tới cuối từ kế tiếp (Ctrl+mũi tên phải).
    WordRight,
    Up,
    Down,
    Home,
    End,
    PageUp(usize),
    PageDown(usize),
}

/// Lớp ký tự cho việc nhảy theo từ: chữ và số một lớp, ký hiệu một lớp. Khoảng trắng do nơi gọi xử lý.
fn word_class(c: char) -> u8 {
    if c.is_alphanumeric() || c == '_' { 0 } else { 1 }
}

/// Loại thao tác, quyết định việc gộp vào nhóm undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Typing,
    Backspace,
    Delete,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Edit {
    Insert { at: Pos, text: String },
    Delete { at: Pos, text: String },
}

#[derive(Clone, Debug)]
struct Group {
    id: u64,
    kind: Kind,
    edits: Vec<Edit>,
    before: Pos,
    after: Pos,
    /// Đọc lại từ đĩa: phải so từng bước với văn bản khi dùng.
    from_disk: bool,
}

/// Con trỏ phụ (ADR 0024): vị trí, đầu neo vùng chọn và cột mong muốn khi lên xuống.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    pub cursor: Pos,
    pub anchor: Option<Pos>,
    pub desired_col: usize,
}

/// Số con trỏ tối đa, con trỏ chính tính trong đó (ADR 0024).
pub const MAX_CARETS: usize = 500;

/// Kết quả của `Document::select_next_same`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextSame {
    /// Đã chọn từ dưới con trỏ, hoặc chọn thêm một chỗ giống.
    Selected,
    /// Không có gì để tìm, hoặc không còn chỗ giống nào chưa chọn.
    None,
    /// Đã đủ `MAX_CARETS`.
    Full,
}

#[derive(Clone, Debug)]
pub struct Document {
    lines: Vec<String>,
    cursor: Pos,
    /// Đầu cố định của vùng chọn. `None` hoặc trùng con trỏ nghĩa là không chọn gì.
    anchor: Option<Pos>,
    desired_col: usize,
    eol: Eol,
    final_newline: bool,
    undo: Vec<Group>,
    redo: Vec<Group>,
    next_id: u64,
    /// Id của nhóm trên cùng lúc lưu lần cuối. `None` là lịch sử rỗng.
    saved: Option<u64>,
    /// Khi `true`, thao tác kế tiếp không gộp vào nhóm hiện tại.
    sealed: bool,
    /// Tăng mỗi lần văn bản đổi, kể cả khi hoàn tác.
    revision: u64,
    /// Chỉ đọc (ADR 0022: file ngoài thư mục khi nhảy tới khai báo). Mọi lệnh sửa bị bỏ qua.
    read_only: bool,
    /// Con trỏ phụ (ADR 0024). Con trỏ chính là `cursor` và `anchor`.
    extra: Vec<Caret>,
}

impl Default for Document {
    fn default() -> Self {
        Self::parse("")
    }
}

impl Document {
    /// Đọc nội dung đã giải mã UTF-8. Kiểu xuống dòng là CRLF nếu đa số là CRLF.
    pub fn parse(text: &str) -> Self {
        let lf = text.matches('\n').count();
        let crlf = text.matches("\r\n").count();
        let eol = if lf > 0 && crlf * 2 > lf { Eol::Crlf } else { Eol::Lf };
        let final_newline = text.ends_with('\n');
        let body = if final_newline { &text[..text.len() - 1] } else { text };
        let pieces: Vec<&str> = body.split('\n').collect();
        let last = pieces.len() - 1;
        let lines = pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| {
                // Chỉ bỏ '\r' của dòng có '\n' theo sau, giữ nguyên ký tự '\r' lẻ.
                let followed_by_newline = index < last || final_newline;
                match eol {
                    Eol::Crlf if followed_by_newline => piece.strip_suffix('\r').unwrap_or(piece).to_string(),
                    _ => (*piece).to_string(),
                }
            })
            .collect();
        Self {
            lines,
            cursor: Pos::default(),
            anchor: None,
            desired_col: 0,
            eol,
            final_newline,
            undo: Vec::new(),
            redo: Vec::new(),
            next_id: 0,
            saved: None,
            sealed: true,
            revision: 0,
            read_only: false,
            extra: Vec::new(),
        }
    }

    /// Thay toàn bộ bằng nội dung vừa đọc lại từ đĩa, thành một bước hoàn tác được. Giữ dòng và
    /// cột của con trỏ nếu còn. Kết quả được coi là đã lưu.
    pub fn reload(&mut self, text: &str) {
        self.extra.clear();
        let fresh = Self::parse(text);
        let cursor = self.cursor;
        if self.lines != fresh.lines {
            let line = self.lines.len() - 1;
            let end = Pos { line, col: char_len(&self.lines[line]) };
            // Đọc lại từ đĩa là việc của app, không phải lệnh sửa của người dùng: cho qua chế độ chỉ đọc.
            let read_only = std::mem::replace(&mut self.read_only, false);
            self.replace_each(&[(Pos::default(), end)], &fresh.lines.join("\n"));
            self.read_only = read_only;
        }
        self.eol = fresh.eol;
        self.final_newline = fresh.final_newline;
        self.goto(cursor);
        self.mark_saved();
    }

    /// Văn bản để ghi ra file. File có CRLF được ghi lại bằng CRLF.
    pub fn to_text(&self) -> String {
        let sep = match self.eol {
            Eol::Lf => "\n",
            Eol::Crlf => "\r\n",
        };
        let mut out = self.lines.join(sep);
        if self.final_newline {
            out.push_str(sep);
        }
        out
    }

    pub fn eol(&self) -> Eol {
        self.eol
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, index: usize) -> &str {
        &self.lines[index]
    }

    pub fn cursor(&self) -> Pos {
        self.cursor
    }

    /// Đặt chế độ chỉ đọc. Khi bật, mọi lệnh sửa (kể cả hoàn tác) không làm gì.
    pub fn set_read_only(&mut self, on: bool) {
        self.read_only = on;
    }

    /// Từ (chữ, số, `_` và dấu tổ hợp) chứa `pos`, dạng (đầu, cuối) trên cùng dòng. Không nằm trong từ thì `None`.
    pub fn word_at(&self, pos: Pos) -> Option<(Pos, Pos)> {
        let chars: Vec<char> = self.lines.get(pos.line)?.chars().collect();
        let word = is_word;
        if !chars.get(pos.col).is_some_and(|&c| word(c)) {
            return None;
        }
        let start = (0..pos.col).rev().take_while(|&i| word(chars[i])).last().unwrap_or(pos.col);
        let end = (pos.col..chars.len()).take_while(|&i| word(chars[i])).last().map_or(pos.col, |i| i + 1);
        Some((Pos { line: pos.line, col: start }, Pos { line: pos.line, col: end }))
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// `true` khi trạng thái hiện tại khác bản đã lưu lần cuối.
    pub fn is_modified(&self) -> bool {
        self.top_id() != self.saved
    }

    /// Đánh dấu bản hiện tại là đã lưu. Gọi sau khi ghi file thành công.
    pub fn mark_saved(&mut self) {
        self.sealed = true;
        self.saved = self.top_id();
    }

    /// Chuẩn bị ghi bản hiện tại ở luồng khác: chữ gõ từ giờ thuộc nhóm hoàn tác mới. Trả mốc để đưa vào `mark_saved_at`.
    pub fn save_point(&mut self) -> Option<u64> {
        self.sealed = true;
        self.top_id()
    }

    /// Bản ở mốc `point` đã nằm trên đĩa. Sửa thêm từ đó thì vẫn là chưa lưu.
    pub fn mark_saved_at(&mut self, point: Option<u64>) {
        self.saved = point;
    }

    /// Vùng chọn `[đầu, cuối)` theo thứ tự trong văn bản. `None` nếu rỗng.
    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let anchor = self.anchor?;
        (anchor != self.cursor).then(|| (anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    /// Văn bản đang chọn, xuống dòng là `\n`.
    /// Với nhiều con trỏ, các đoạn chọn được nối bằng `\n` theo thứ tự trong văn bản.
    pub fn selected_text(&self) -> Option<String> {
        let mut parts: Vec<(Pos, String)> = self
            .caret_states()
            .iter()
            .filter_map(|caret| {
                let anchor = caret.anchor.filter(|anchor| *anchor != caret.cursor)?;
                let (start, end) = (anchor.min(caret.cursor), anchor.max(caret.cursor));
                Some((start, self.text_between(start, end)))
            })
            .collect();
        if parts.is_empty() {
            return None;
        }
        parts.sort_by_key(|(start, _)| *start);
        Some(parts.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join("\n"))
    }

    /// Di chuyển con trỏ. `extend` (giữ Shift) kéo dài vùng chọn, không thì bỏ chọn.
    /// Khi đang chọn mà bấm trái hoặc phải không kèm Shift, con trỏ về mép tương ứng.
    pub fn move_by(&mut self, motion: Motion, extend: bool) {
        if !self.extra.is_empty() {
            self.each_caret(|doc| doc.move_by(motion, extend));
            return;
        }
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else if let Some((start, end)) = self.selection()
            && matches!(motion, Motion::Left | Motion::Right)
        {
            self.goto(if motion == Motion::Left { start } else { end });
            return;
        } else {
            self.anchor = None;
        }
        match motion {
            Motion::Left => self.move_left(),
            Motion::Right => self.move_right(),
            Motion::WordLeft => self.move_word_left(),
            Motion::WordRight => self.move_word_right(),
            Motion::Up => self.move_up(),
            Motion::Down => self.move_down(),
            Motion::Home => self.move_home(),
            Motion::End => self.move_end(),
            Motion::PageUp(rows) => self.page_up(rows),
            Motion::PageDown(rows) => self.page_down(rows),
        }
    }

    /// Kéo vùng chọn tới `pos`, dùng khi kéo chuột hoặc Shift+bấm.
    pub fn extend_to(&mut self, pos: Pos) {
        let anchor = self.anchor.unwrap_or(self.cursor);
        self.goto(pos);
        self.anchor = Some(anchor);
    }

    pub fn select_all(&mut self) {
        let line = self.lines.len() - 1;
        let col = char_len(&self.lines[line]);
        self.goto(Pos { line, col });
        self.anchor = Some(Pos::default());
    }

    /// Xóa vùng chọn thành một bước undo riêng và trả văn bản đã xóa.
    pub fn cut(&mut self) -> Option<String> {
        if self.read_only {
            return None;
        }
        if !self.extra.is_empty() {
            let removed = self.selected_text()?;
            self.edit_carets(|_, _| None, |_, _| String::new());
            return Some(removed);
        }
        let removed = self.remove_selection(Kind::Other)?;
        self.seal();
        Some(removed)
    }

    /// Cả dòng con trỏ kèm xuống dòng, dùng khi chép mà không chọn gì.
    pub fn line_text(&self) -> String {
        format!("{}\n", self.lines[self.cursor.line])
    }

    /// Cắt cả dòng con trỏ, một bước undo. Con trỏ giữ cột ở dòng thế chỗ. Văn bản trống thì `None`.
    pub fn cut_line(&mut self) -> Option<String> {
        self.extra.clear();
        if self.read_only {
            return None;
        }
        let before = self.cursor;
        let (line, len) = (before.line, char_len(&self.lines[before.line]));
        let (start, end) = if line + 1 < self.lines.len() {
            (Pos { line, col: 0 }, Pos { line: line + 1, col: 0 })
        } else if line > 0 {
            // Dòng cuối: bỏ dấu xuống dòng phía trước để dòng biến mất hẳn.
            (Pos { line: line - 1, col: char_len(&self.lines[line - 1]) }, Pos { line, col: len })
        } else if len > 0 {
            (Pos { line, col: 0 }, Pos { line, col: len })
        } else {
            return None;
        };
        let text = self.line_text();
        self.seal();
        let removed = self.delete_raw(start, end);
        self.goto(Pos { line, col: before.col });
        self.record(Kind::Other, Edit::Delete { at: start, text: removed }, before, false);
        self.seal();
        Some(text)
    }

    /// Dán cả dòng lên trên dòng con trỏ. Con trỏ ở lại chữ cũ.
    pub fn paste_line(&mut self, text: &str) {
        self.extra.clear();
        if self.read_only {
            return;
        }
        let at = Pos { line: self.cursor.line, col: 0 };
        self.apply_edits(&[(at, at, text.to_string())]);
    }

    /// Chèn một ký tự. Dấu cách và xuống dòng ngắt nhóm undo.
    pub fn insert_char(&mut self, c: char) {
        if self.read_only {
            return;
        }
        if c == '\n' {
            self.insert_newline();
        } else {
            let mut buf = [0u8; 4];
            self.insert_text(c.encode_utf8(&mut buf), Kind::Typing);
        }
    }

    /// Chèn chuỗi thụt lề (`"    "` hoặc `"\t"`).
    pub fn insert_indent(&mut self, unit: &str) {
        if self.read_only {
            return;
        }
        self.insert_text(unit, Kind::Typing);
    }

    /// Xuống dòng và giữ thụt lề của dòng hiện tại trước con trỏ.
    pub fn insert_newline(&mut self) {
        if self.read_only {
            return;
        }
        if !self.extra.is_empty() {
            self.edit_carets(|_, at| Some((at, at)), |doc, at| format!("\n{}", doc.indent_before(at)));
            return;
        }
        let at = self.selection().map_or(self.cursor, |(start, _)| start);
        let text = format!("\n{}", self.indent_before(at));
        self.insert_text(&text, Kind::Other);
    }

    /// Dán văn bản. CRLF và CR lẻ đổi thành LF. Thao tác dán luôn là nhóm riêng.
    pub fn insert_paste(&mut self, text: &str) {
        if self.read_only {
            return;
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        self.insert_text(&normalized, Kind::Other);
    }

    /// Thay từng đoạn trong `ranges` bằng `text`, tất cả thành một bước undo. `ranges` phải tăng dần và không chồng nhau.
    /// Trả số đoạn đã thay. Sau khi xong con trỏ nằm cuối chỗ thay đầu tiên.
    pub fn replace_each(&mut self, ranges: &[(Pos, Pos)], text: &str) -> usize {
        self.extra.clear();
        if self.read_only {
            return 0;
        }
        if ranges.is_empty() {
            return 0;
        }
        let before = self.cursor;
        self.anchor = None;
        self.seal();
        // Làm từ đoạn cuối lên đầu để vị trí các đoạn trước không đổi. Ghi đúng thứ tự đã làm để undo đảo ngược được.
        for (index, &(start, end)) in ranges.iter().enumerate().rev() {
            let removed = self.delete_raw(start, end);
            self.record(Kind::Other, Edit::Delete { at: start, text: removed }, before, index + 1 != ranges.len());
            self.insert_raw(start, text);
            self.record(Kind::Other, Edit::Insert { at: start, text: text.to_string() }, before, true);
        }
        let (first, _) = ranges[0];
        self.place(end_of(first, text));
        if let Some(group) = self.undo.last_mut() {
            group.after = self.cursor;
        }
        self.seal();
        ranges.len()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Bình luận hoặc bỏ bình luận các dòng đang chọn (hoặc dòng con trỏ) bằng `prefix`, một bước undo.
    /// Mọi dòng có chữ đã có `prefix` thì bỏ, còn lại thì thêm vào cột thụt lề nhỏ nhất. Dòng trống bỏ qua.
    pub fn toggle_comment(&mut self, prefix: &str) -> bool {
        self.extra.clear();
        if self.read_only {
            return false;
        }
        if prefix.is_empty() {
            return false;
        }
        let selected = self.selection().is_some();
        let (first, last) = match self.selection() {
            Some((start, end)) => {
                let last = if end.col == 0 && end.line > start.line { end.line - 1 } else { end.line };
                (start.line, last)
            }
            None => (self.cursor.line, self.cursor.line),
        };
        let indent = |line: &str| line.chars().take_while(|c| c.is_whitespace()).count();
        let rows: Vec<usize> = (first..=last).filter(|&l| !self.lines[l].trim().is_empty()).collect();
        if rows.is_empty() {
            return false;
        }
        let width = prefix.chars().count();
        let all_commented = rows.iter().all(|&l| {
            let line = &self.lines[l];
            line.chars().skip(indent(line)).collect::<String>().starts_with(prefix)
        });
        let edits: Vec<(Pos, Pos, String)> = if all_commented {
            rows.iter()
                .map(|&l| {
                    let at = indent(&self.lines[l]);
                    let after: String = self.lines[l].chars().skip(at + width).collect();
                    let extra = usize::from(after.starts_with(' '));
                    (Pos { line: l, col: at }, Pos { line: l, col: at + width + extra }, String::new())
                })
                .collect()
        } else {
            let col = rows.iter().map(|&l| indent(&self.lines[l])).min().unwrap_or(0);
            rows.iter().map(|&l| (Pos { line: l, col }, Pos { line: l, col }, format!("{prefix} "))).collect()
        };
        let done = self.apply_edits(&edits);
        // Giữ vùng chọn để bấm lần nữa thì bỏ bình luận đúng các dòng đó.
        if done && selected {
            let end = self.lines[last].chars().count();
            self.goto(Pos { line: first, col: 0 });
            self.extend_to(Pos { line: last, col: end });
        }
        done
    }

    /// Bọc đoạn chọn (hoặc phần chữ của dòng con trỏ) bằng `open` và `close`. Đoạn đã bọc thì bỏ cặp đó.
    /// Một bước undo. Không có chữ thì không làm gì.
    pub fn toggle_block(&mut self, open: &str, close: &str) -> bool {
        self.extra.clear();
        if self.read_only {
            return false;
        }
        let (start, end) = match self.selection() {
            Some(range) => range,
            None => {
                let line = self.cursor.line;
                let text = &self.lines[line];
                let from = text.chars().take_while(|c| c.is_whitespace()).count();
                let to = text.trim_end().chars().count();
                if from >= to {
                    return false;
                }
                (Pos { line, col: from }, Pos { line, col: to })
            }
        };
        let text = self.selected_text().unwrap_or_else(|| {
            let line: String = self.lines[start.line].chars().skip(start.col).collect();
            line.chars().take(end.col.saturating_sub(start.col)).collect()
        });
        let (open_len, close_len) = (open.chars().count(), close.chars().count());
        let edits: Vec<(Pos, Pos, String)> = if text.starts_with(open) && text.ends_with(close) && text.chars().count() >= open_len + close_len {
            if end.line == start.line && end.col < start.col + open_len + close_len {
                return false;
            }
            let close_at = Pos { line: end.line, col: end.col - close_len };
            vec![
                (start, Pos { line: start.line, col: start.col + open_len }, String::new()),
                (close_at, end, String::new()),
            ]
        } else {
            vec![(start, start, open.to_string()), (end, end, close.to_string())]
        };
        self.apply_edits(&edits)
    }

    /// Các đoạn phải nằm trong văn bản và không chồng nhau. `edits` xếp theo điểm đầu.
    pub fn can_apply(&self, edits: &[(Pos, Pos, String)]) -> bool {
        let exists = |pos: Pos| pos.line < self.lines.len() && pos.col <= char_len(&self.lines[pos.line]);
        edits.iter().all(|(start, end, _)| start <= end && exists(*start) && exists(*end))
            && edits.windows(2).all(|pair| pair[0].1 <= pair[1].0)
    }

    /// Nhiều đoạn, mỗi đoạn một nội dung, thành một bước hoàn tác. Con trỏ ở lại chỗ chữ cũ.
    /// Có đoạn không hợp lệ thì không sửa gì và trả `false`.
    pub fn apply_edits(&mut self, edits: &[(Pos, Pos, String)]) -> bool {
        self.extra.clear();
        if self.read_only {
            return false;
        }
        if edits.is_empty() || !self.can_apply(edits) {
            return edits.is_empty();
        }
        let before = self.cursor;
        let mut cursor = self.cursor;
        self.anchor = None;
        self.seal();
        // Từ cuối lên đầu để vị trí các đoạn trước không đổi.
        for (index, (start, end, text)) in edits.iter().enumerate().rev() {
            let (start, end) = (*start, *end);
            let removed = self.delete_raw(start, end);
            self.record(Kind::Other, Edit::Delete { at: start, text: removed }, before, index + 1 != edits.len());
            self.insert_raw(start, text);
            self.record(Kind::Other, Edit::Insert { at: start, text: text.clone() }, before, true);
            let new_end = end_of(start, text);
            if end <= cursor {
                if end.line == cursor.line {
                    cursor.col = new_end.col + (cursor.col - end.col);
                }
                cursor.line = cursor.line + new_end.line - end.line;
            } else if start < cursor {
                cursor = new_end;
            }
        }
        self.place(cursor);
        if let Some(group) = self.undo.last_mut() {
            group.after = self.cursor;
        }
        self.seal();
        true
    }

    /// Xóa cụm ký tự trước con trỏ. Ở đầu dòng thì nối với dòng trước.
    pub fn backspace(&mut self) {
        if self.read_only {
            return;
        }
        if !self.extra.is_empty() {
            self.edit_carets(|doc, at| doc.before_caret(at), |_, _| String::new());
            return;
        }
        if self.remove_selection(Kind::Other).is_some() {
            self.seal();
            return;
        }
        let before = self.cursor;
        let start = if before.col > 0 {
            Pos { line: before.line, col: left_col(&self.lines[before.line], before.col) }
        } else if before.line > 0 {
            let prev = &self.lines[before.line - 1];
            Pos { line: before.line - 1, col: char_len(prev) }
        } else {
            return;
        };
        let removed = self.delete_raw(start, before);
        if removed.is_empty() {
            return;
        }
        self.place(start);
        self.record(Kind::Backspace, Edit::Delete { at: start, text: removed }, before, false);
    }

    /// Xóa cụm ký tự sau con trỏ. Ở cuối dòng thì nối với dòng sau.
    pub fn delete_forward(&mut self) {
        if self.read_only {
            return;
        }
        if !self.extra.is_empty() {
            self.edit_carets(|doc, at| doc.after_caret(at), |_, _| String::new());
            return;
        }
        if self.remove_selection(Kind::Other).is_some() {
            self.seal();
            return;
        }
        let before = self.cursor;
        let line = &self.lines[before.line];
        let end = if before.col < char_len(line) {
            Pos { line: before.line, col: right_col(line, before.col) }
        } else if before.line + 1 < self.lines.len() {
            Pos { line: before.line + 1, col: 0 }
        } else {
            return;
        };
        let removed = self.delete_raw(before, end);
        if removed.is_empty() {
            return;
        }
        self.record(Kind::Delete, Edit::Delete { at: before, text: removed }, before, false);
    }

    pub fn move_left(&mut self) {
        self.seal();
        let Pos { line, col } = self.cursor;
        if col > 0 {
            let target = left_col(&self.lines[line], col);
            self.place(Pos { line, col: target });
        } else if line > 0 {
            let len = char_len(&self.lines[line - 1]);
            self.place(Pos { line: line - 1, col: len });
        }
    }

    /// Bỏ khoảng trắng rồi bỏ cả một cụm cùng lớp ký tự. Đầu dòng thì lên cuối dòng trên.
    pub fn move_word_left(&mut self) {
        self.seal();
        let Pos { line, col } = self.cursor;
        if col == 0 {
            if line > 0 {
                self.place(Pos { line: line - 1, col: char_len(&self.lines[line - 1]) });
            }
            return;
        }
        let chars: Vec<char> = self.lines[line].chars().collect();
        let mut at = col;
        while at > 0 && chars[at - 1].is_whitespace() {
            at -= 1;
        }
        if at > 0 {
            let class = word_class(chars[at - 1]);
            while at > 0 && !chars[at - 1].is_whitespace() && word_class(chars[at - 1]) == class {
                at -= 1;
            }
        }
        self.place(Pos { line, col: at });
    }

    /// Bỏ khoảng trắng rồi tới hết cụm cùng lớp ký tự. Cuối dòng thì xuống đầu dòng sau.
    pub fn move_word_right(&mut self) {
        self.seal();
        let Pos { line, col } = self.cursor;
        let chars: Vec<char> = self.lines[line].chars().collect();
        if col >= chars.len() {
            if line + 1 < self.lines.len() {
                self.place(Pos { line: line + 1, col: 0 });
            }
            return;
        }
        let mut at = col;
        while at < chars.len() && chars[at].is_whitespace() {
            at += 1;
        }
        if at < chars.len() {
            let class = word_class(chars[at]);
            while at < chars.len() && !chars[at].is_whitespace() && word_class(chars[at]) == class {
                at += 1;
            }
        }
        self.place(Pos { line, col: at });
    }

    pub fn move_right(&mut self) {
        self.seal();
        let Pos { line, col } = self.cursor;
        let text = &self.lines[line];
        if col < char_len(text) {
            let target = right_col(text, col);
            self.place(Pos { line, col: target });
        } else if line + 1 < self.lines.len() {
            self.place(Pos { line: line + 1, col: 0 });
        }
    }

    pub fn move_up(&mut self) {
        self.seal();
        if self.cursor.line > 0 {
            self.cursor.line -= 1;
            self.cursor.col = snap(&self.lines[self.cursor.line], self.desired_col);
        }
    }

    pub fn move_down(&mut self) {
        self.seal();
        if self.cursor.line + 1 < self.lines.len() {
            self.cursor.line += 1;
            self.cursor.col = snap(&self.lines[self.cursor.line], self.desired_col);
        }
    }

    pub fn page_up(&mut self, rows: usize) {
        self.seal();
        self.cursor.line = self.cursor.line.saturating_sub(rows.max(1));
        self.cursor.col = snap(&self.lines[self.cursor.line], self.desired_col);
    }

    pub fn page_down(&mut self, rows: usize) {
        self.seal();
        self.cursor.line = (self.cursor.line + rows.max(1)).min(self.lines.len() - 1);
        self.cursor.col = snap(&self.lines[self.cursor.line], self.desired_col);
    }

    pub fn move_home(&mut self) {
        self.seal();
        self.place(Pos { line: self.cursor.line, col: 0 });
    }

    pub fn move_end(&mut self) {
        self.seal();
        let len = char_len(&self.lines[self.cursor.line]);
        self.place(Pos { line: self.cursor.line, col: len });
    }

    /// Đặt con trỏ tới `pos`, kẹp vào văn bản. Dùng khi nhảy tới kết quả tìm.
    pub fn goto(&mut self, pos: Pos) {
        self.extra.clear();
        self.seal();
        self.anchor = None;
        let line = pos.line.min(self.lines.len() - 1);
        let col = pos.col.min(char_len(&self.lines[line]));
        self.place(Pos { line, col: snap(&self.lines[line], col) });
    }

    /// Bấm đúp: chọn cả từ chứa `at`. Không nằm trong từ nào thì chỉ đặt con trỏ.
    pub fn select_word(&mut self, at: Pos) {
        self.extra.clear();
        match self.word_at(at) {
            Some((from, to)) => {
                self.seal();
                self.anchor = Some(from);
                self.place(to);
            }
            None => self.goto(at),
        }
    }

    /// Hoàn tác nhóm gần nhất. Trả `false` nếu không còn gì để hoàn tác.
    pub fn undo(&mut self) -> bool {
        self.extra.clear();
        if self.read_only {
            return false;
        }
        let clean = !self.is_modified();
        let Some(group) = self.undo.pop() else {
            return false;
        };
        if !self.replay(&group, true) {
            self.forget_history(clean);
            return false;
        }
        self.place(group.before);
        self.anchor = None;
        self.sealed = true;
        self.redo.push(group);
        true
    }

    /// Làm lại nhóm vừa hoàn tác. Trả `false` nếu không có gì để làm lại.
    pub fn redo(&mut self) -> bool {
        self.extra.clear();
        if self.read_only {
            return false;
        }
        let clean = !self.is_modified();
        let Some(group) = self.redo.pop() else {
            return false;
        };
        if !self.replay(&group, false) {
            self.forget_history(clean);
            return false;
        }
        self.place(group.after);
        self.anchor = None;
        self.sealed = true;
        self.undo.push(group);
        true
    }

    /// Con trỏ chính và con trỏ phụ, con trỏ chính đứng đầu.
    fn caret_states(&self) -> Vec<Caret> {
        let mut all = vec![self.state()];
        all.extend(self.extra.iter().copied());
        all
    }

    fn state(&self) -> Caret {
        Caret { cursor: self.cursor, anchor: self.anchor, desired_col: self.desired_col }
    }

    fn load(&mut self, caret: Caret) {
        self.cursor = caret.cursor;
        self.anchor = caret.anchor;
        self.desired_col = caret.desired_col;
    }

    /// Chạy `step` trên từng con trỏ rồi gộp lại. Con trỏ chính luôn là con trỏ đầu tiên.
    fn each_caret(&mut self, mut step: impl FnMut(&mut Self)) {
        let states = self.caret_states();
        self.extra.clear();
        let mut results = Vec::with_capacity(states.len());
        for caret in states {
            self.load(caret);
            step(self);
            results.push(self.state());
        }
        let mut iter = results.into_iter();
        if let Some(primary) = iter.next() {
            self.load(primary);
        }
        self.extra = iter.collect();
        self.merge_carets();
    }

    /// Bỏ con trỏ trùng vị trí với con trỏ chính hoặc với nhau, và giữ trong giới hạn.
    fn merge_carets(&mut self) {
        let primary = (self.cursor, self.anchor);
        // Sắp xếp để con trỏ trùng nằm cạnh nhau, không phải so từng cặp.
        self.extra.retain(|caret| (caret.cursor, caret.anchor) != primary);
        self.extra.sort_by_key(|caret| (caret.cursor, caret.anchor));
        self.extra.dedup_by_key(|caret| (caret.cursor, caret.anchor));
        self.extra.truncate(MAX_CARETS - 1);
    }

    /// Các con trỏ phụ, không tính con trỏ chính.
    pub fn extra_carets(&self) -> &[Caret] {
        &self.extra
    }

    /// Thêm con trỏ ngay phía dưới (hoặc trên) con trỏ ngoài cùng. Không có dòng để đi thì không thêm.
    /// Đã đủ `MAX_CARETS` thì không thêm.
    pub fn add_caret(&mut self, below: bool) {
        if self.extra.len() + 1 >= MAX_CARETS {
            return;
        }
        let all = self.caret_states();
        let edge = if below { all.iter().max_by_key(|c| c.cursor) } else { all.iter().min_by_key(|c| c.cursor) };
        let Some(&edge) = edge else {
            return;
        };
        let saved = self.state();
        self.load(Caret { anchor: None, ..edge });
        if below {
            self.move_down();
        } else {
            self.move_up();
        }
        let moved = self.state();
        self.load(saved);
        if moved.cursor != edge.cursor {
            self.extra.push(Caret { anchor: None, ..moved });
            self.merge_carets();
        }
    }

    /// Đặt một con trỏ cho mỗi vùng `(đầu, cuối)`. Con trỏ đầu tiên thành con trỏ chính. Vùng rỗng hoặc ngoài văn bản bị bỏ.
    pub fn select_ranges(&mut self, ranges: &[(Pos, Pos)]) {
        let carets: Vec<Caret> = ranges
            .iter()
            .filter(|(start, end)| start < end && self.exists(*start) && self.exists(*end))
            .map(|&(start, end)| Caret { cursor: end, anchor: Some(start), desired_col: end.col })
            .collect();
        let Some((first, rest)) = carets.split_first() else {
            return;
        };
        self.seal();
        self.load(*first);
        self.extra = rest.to_vec();
        self.merge_carets();
    }

    /// Đặt các con trỏ, mỗi con trỏ là `(neo, con trỏ)`. Phần tử đầu là con trỏ chính. Vị trí ngoài văn bản bị bỏ.
    pub fn set_carets(&mut self, carets: &[(Pos, Pos)]) {
        let mut carets = carets
            .iter()
            .filter(|(anchor, cursor)| self.exists(*anchor) && self.exists(*cursor))
            .map(|&(anchor, cursor)| Caret { cursor, anchor: Some(anchor).filter(|at| *at != cursor), desired_col: cursor.col })
            .collect::<Vec<_>>()
            .into_iter();
        let Some(main) = carets.next() else {
            return;
        };
        self.seal();
        self.load(main);
        self.extra = carets.collect();
        self.merge_carets();
    }

    /// Nhân đôi thành một bước hoàn tác. Con trỏ không chọn gì thì chép cả dòng xuống dưới và đi theo bản mới;
    /// có chọn thì chép đoạn đó ngay sau nó và chọn bản mới. Nhiều con trỏ trên một dòng chỉ chép dòng đó một lần.
    pub fn duplicate(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let mut edits: Vec<(Pos, String)> = Vec::new();
        // Mỗi con trỏ: thuộc lần chèn nào, và vị trí của nó khi mới có riêng lần chèn đó.
        let mut carets: Vec<(usize, Caret)> = Vec::new();
        let mut lines = std::collections::HashMap::new();
        for caret in self.caret_states() {
            match caret.anchor.filter(|anchor| *anchor != caret.cursor) {
                Some(anchor) => {
                    let (start, end) = (anchor.min(caret.cursor), anchor.max(caret.cursor));
                    let text = self.text_between(start, end);
                    let last = end_of(end, &text);
                    let (cursor, anchor) = if caret.cursor == end { (last, end) } else { (end, last) };
                    carets.push((edits.len(), Caret { cursor, anchor: Some(anchor), desired_col: cursor.col }));
                    edits.push((end, text));
                }
                None => {
                    let line = caret.cursor.line;
                    let index = *lines.entry(line).or_insert_with(|| {
                        edits.push((Pos { line, col: char_len(&self.lines[line]) }, format!("\n{}", self.lines[line])));
                        edits.len() - 1
                    });
                    let cursor = Pos { line: line + 1, ..caret.cursor };
                    carets.push((index, Caret { cursor, anchor: None, desired_col: caret.desired_col }));
                }
            }
        }
        let mut order: Vec<usize> = (0..edits.len()).collect();
        order.sort_by_key(|&index| edits[index].0);
        let sorted: Vec<(Pos, Pos, String)> =
            order.iter().map(|&index| (edits[index].0, edits[index].0, edits[index].1.clone())).collect();
        // Các lần chèn đứng trước đẩy con trỏ đi, tính từ lần gần nhất ngược về đầu văn bản.
        for (index, caret) in &mut carets {
            let rank = order.iter().position(|other| other == index).unwrap_or(0);
            for (at, _, text) in sorted[..rank].iter().rev() {
                let end = end_of(*at, text);
                let shift = |pos: &mut Pos| {
                    if pos.line == at.line {
                        pos.col = pos.col - at.col + end.col;
                    }
                    pos.line += end.line - at.line;
                };
                shift(&mut caret.cursor);
                caret.anchor.as_mut().map(shift);
            }
        }
        if !self.apply_edits(&sorted) {
            return false;
        }
        let mut carets = carets.into_iter().map(|(_, caret)| caret);
        if let Some(main) = carets.next() {
            self.load(main);
        }
        if let Some(group) = self.undo.last_mut() {
            group.after = self.cursor;
        }
        self.extra = carets.collect();
        self.merge_carets();
        true
    }

    /// Lần đầu chọn từ dưới con trỏ. Những lần sau chọn thêm chỗ giống kế tiếp, hết văn bản thì vòng về đầu.
    /// Chỗ vừa chọn thành con trỏ chính. Phân biệt hoa thường; đang chọn trọn một từ thì chỉ nhận trọn từ.
    /// Đoạn chọn nhiều dòng không được tìm.
    pub fn select_next_same(&mut self) -> NextSame {
        let Some((start, end)) = self.selection() else {
            self.each_caret(|doc| {
                let at = doc.cursor;
                // Con trỏ đứng ngay sau từ cũng tính là ở trong từ đó.
                let before = Pos { col: at.col.saturating_sub(1), ..at };
                if doc.selection().is_none()
                    && let Some((from, to)) = doc.word_at(at).or_else(|| doc.word_at(before))
                {
                    doc.seal();
                    doc.anchor = Some(from);
                    doc.place(to);
                }
            });
            return if self.selection().is_some() { NextSame::Selected } else { NextSame::None };
        };
        if start.line != end.line {
            return NextSame::None;
        }
        if self.extra.len() + 1 >= MAX_CARETS {
            return NextSame::Full;
        }
        let wanted = self.text_between(start, end);
        let whole = self.word_at(start) == Some((start, end));
        let taken: Vec<(Pos, Pos)> = self
            .caret_states()
            .iter()
            .filter_map(|caret| caret.anchor.map(|anchor| (anchor.min(caret.cursor), anchor.max(caret.cursor))))
            .collect();
        let (width, count) = (end.col - start.col, self.lines.len());
        for step in 0..=count {
            let line = (start.line + step) % count;
            let text = &self.lines[line];
            let (mut byte, mut col) = (0, 0);
            for (at, _) in text.match_indices(&wanted) {
                col += char_len(&text[byte..at]);
                byte = at;
                // Dòng đang đứng được xem hai lần: phần sau chỗ chọn trước tiên, phần trước nó cuối cùng.
                if (step == 0 && col < end.col) || (step == count && col >= start.col) {
                    continue;
                }
                let next = text[at + wanted.len()..].chars().next();
                let inside_word = whole && (text[..at].chars().next_back().is_some_and(is_word) || next.is_some_and(is_word));
                let (from, to) = (Pos { line, col }, Pos { line, col: col + width });
                if inside_word || next.is_some_and(is_combining) || taken.iter().any(|(s, e)| from < *e && *s < to) {
                    continue;
                }
                self.seal();
                self.extra.push(self.state());
                self.load(Caret { cursor: to, anchor: Some(from), desired_col: to.col });
                self.merge_carets();
                return NextSame::Selected;
            }
        }
        NextSame::None
    }

    fn exists(&self, pos: Pos) -> bool {
        pos.line < self.lines.len() && pos.col <= char_len(&self.lines[pos.line])
    }

    /// Xuống dòng và thụt lề theo dòng của `at`.
    fn indent_before(&self, at: Pos) -> String {
        self.lines[at.line].chars().take(at.col).take_while(|c| *c == ' ' || *c == '\t').collect()
    }

    /// Đoạn cần xóa để Backspace tại `at`: ký tự trước, hoặc dấu xuống dòng ở đầu dòng.
    fn before_caret(&self, at: Pos) -> Option<(Pos, Pos)> {
        if at.col > 0 {
            Some((Pos { line: at.line, col: left_col(&self.lines[at.line], at.col) }, at))
        } else if at.line > 0 {
            Some((Pos { line: at.line - 1, col: char_len(&self.lines[at.line - 1]) }, at))
        } else {
            None
        }
    }

    /// Đoạn cần xóa để Delete tại `at`: ký tự sau, hoặc dấu xuống dòng ở cuối dòng.
    fn after_caret(&self, at: Pos) -> Option<(Pos, Pos)> {
        let line = &self.lines[at.line];
        if at.col < char_len(line) {
            Some((at, Pos { line: at.line, col: right_col(line, at.col) }))
        } else if at.line + 1 < self.lines.len() {
            Some((at, Pos { line: at.line + 1, col: 0 }))
        } else {
            None
        }
    }

    /// Bắt đầu của mỗi dòng theo số ký tự từ đầu văn bản (mỗi dòng cộng 1 cho dấu xuống dòng).
    fn line_offsets(&self) -> Vec<usize> {
        let mut offsets = Vec::with_capacity(self.lines.len());
        let mut total = 0;
        for line in &self.lines {
            offsets.push(total);
            total += char_len(line) + 1;
        }
        offsets
    }

    /// Sửa tại mọi con trỏ thành một bước undo. Con trỏ có vùng chọn thay vùng đó. Con trỏ không chọn
    /// dùng `plan` để lấy đoạn cần thay (`None` là bỏ qua). `text` cho nội dung thay ở đoạn đó.
    fn edit_carets(
        &mut self,
        plan: impl Fn(&Self, Pos) -> Option<(Pos, Pos)>,
        text: impl Fn(&Self, Pos) -> String,
    ) {
        if self.read_only {
            return;
        }
        let before = self.cursor;
        let mut items: Vec<(usize, Pos, Pos, String)> = Vec::new();
        for (index, caret) in self.caret_states().iter().enumerate() {
            let range = match caret.anchor {
                Some(anchor) if anchor != caret.cursor => Some((anchor.min(caret.cursor), anchor.max(caret.cursor))),
                _ => plan(self, caret.cursor),
            };
            if let Some((start, end)) = range {
                let inserted = text(self, start);
                items.push((index, start, end, inserted));
            }
        }
        items.sort_by_key(|item| (item.1, item.2));
        // Đoạn chồng lên đoạn trước, hoặc bắt đầu cùng chỗ, thì bỏ con trỏ đó.
        let mut edits: Vec<(usize, Pos, Pos, String)> = Vec::new();
        for item in items {
            if edits.last().is_some_and(|prev| item.1 < prev.2 || item.1 == prev.1) {
                continue;
            }
            edits.push(item);
        }
        if edits.is_empty() {
            return;
        }
        // Vị trí con trỏ sau khi sửa, tính bằng số ký tự từ đầu văn bản.
        let offsets = self.line_offsets();
        let absolute = |pos: Pos| offsets[pos.line] + pos.col;
        let mut shift: isize = 0;
        let mut finals: Vec<(usize, usize)> = Vec::with_capacity(edits.len());
        for (index, start, end, inserted) in &edits {
            let start_abs = (absolute(*start) as isize + shift) as usize;
            let removed = absolute(*end) - absolute(*start);
            let added = inserted.chars().count();
            shift += added as isize - removed as isize;
            finals.push((*index, start_abs + added));
        }
        self.extra.clear();
        self.anchor = None;
        self.seal();
        // Từ cuối lên đầu để vị trí các đoạn trước không đổi. Chỉ đoạn cuối cùng mới mở nhóm undo mới.
        for (position, (_, start, end, inserted)) in edits.iter().enumerate().rev() {
            let removed = self.delete_raw(*start, *end);
            self.record(Kind::Other, Edit::Delete { at: *start, text: removed }, before, position + 1 != edits.len());
            self.insert_raw(*start, inserted);
            self.record(Kind::Other, Edit::Insert { at: *start, text: inserted.clone() }, before, true);
        }
        let offsets = self.line_offsets();
        let to_pos = |at: usize| {
            let line = offsets.partition_point(|&start| start <= at).max(1) - 1;
            Pos { line, col: at - offsets[line] }
        };
        let mut positions: Vec<(usize, Pos)> = finals.into_iter().map(|(index, at)| (index, to_pos(at))).collect();
        let primary = positions.iter().position(|(index, _)| *index == 0).unwrap_or(0);
        let (_, primary_pos) = positions.remove(primary);
        self.place(primary_pos);
        self.extra = positions
            .into_iter()
            .map(|(_, pos)| Caret { cursor: pos, anchor: None, desired_col: pos.col })
            .collect();
        self.merge_carets();
        if let Some(group) = self.undo.last_mut() {
            group.after = self.cursor;
        }
        self.seal();
    }

    /// Lịch sử để cất ra đĩa, các bước mới nhất trước, trong khoảng `limit` byte chữ.
    pub fn history(&self, limit: usize) -> History {
        let mut left = limit;
        let mut newest = |groups: &[Group]| {
            let mut out: Vec<Change> = Vec::new();
            for group in groups.iter().rev() {
                let change = Change { steps: steps_of(&group.edits), before: group.before, after: group.after };
                // Mỗi bước tốn thêm vài chục byte cho vị trí.
                let cost: usize = change.steps.iter().map(|step| step.text.len() + 40).sum::<usize>() + 40;
                if cost > left {
                    left = 0;
                    break;
                }
                left -= cost;
                out.push(change);
            }
            out.reverse();
            out
        };
        History {
            undo: newest(&self.undo),
            redo: newest(&self.redo),
            final_newline: self.final_newline,
            crlf: self.eol == Eol::Crlf,
        }
    }

    /// Dùng lại lịch sử đã cất cho văn bản vừa mở. Không chạy thử ở đây để mở file nhanh:
    /// từng bước được so với văn bản khi hoàn tác tới nó, không khớp thì bỏ lịch sử và văn bản giữ nguyên.
    pub fn restore_history(&mut self, history: History) -> bool {
        if !self.undo.is_empty() || !self.redo.is_empty() || history.is_empty() {
            return false;
        }
        // Đưa cách chia dòng về đúng như lúc cất. Văn bản ghi ra file phải y nguyên.
        let eol = if history.crlf { Eol::Crlf } else { Eol::Lf };
        let one_line = self.lines.len() == 1 && !self.final_newline;
        if eol != self.eol && !one_line {
            return false;
        }
        self.eol = eol;
        if self.final_newline && !history.final_newline {
            self.lines.push(String::new());
            self.final_newline = false;
        }
        let mut group = |change: Change| {
            self.next_id += 1;
            let edits = change
                .steps
                .into_iter()
                .map(|Step { insert, at, text }| if insert { Edit::Insert { at, text } } else { Edit::Delete { at, text } })
                .collect();
            Group { id: self.next_id, kind: Kind::Other, edits, before: change.before, after: change.after, from_disk: true }
        };
        let undo: Vec<Group> = history.undo.into_iter().map(&mut group).collect();
        let redo: Vec<Group> = history.redo.into_iter().map(&mut group).collect();
        self.undo = undo;
        self.redo = redo;
        self.mark_saved();
        true
    }

    /// Hoàn tác (`back`) hoặc làm lại một nhóm. Nhóm đọc từ đĩa mà có bước không khớp thì trả văn bản
    /// về như cũ và trả `false`.
    fn replay(&mut self, group: &Group, back: bool) -> bool {
        let count = group.edits.len();
        let nth = |step: usize| &group.edits[if back { count - 1 - step } else { step }];
        for step in 0..count {
            if !self.apply_step(nth(step), back, group.from_disk) {
                (0..step).rev().for_each(|done| {
                    self.apply_step(nth(done), !back, false);
                });
                return false;
            }
        }
        let cursor = if back { group.before } else { group.after };
        if group.from_disk && !self.exists(cursor) {
            (0..count).rev().for_each(|done| {
                self.apply_step(nth(done), !back, false);
            });
            return false;
        }
        true
    }

    fn apply_step(&mut self, edit: &Edit, back: bool, check: bool) -> bool {
        let (insert, at, text) = match edit {
            Edit::Insert { at, text } => (!back, *at, text),
            Edit::Delete { at, text } => (back, *at, text),
        };
        if check && !self.exists(at) {
            return false;
        }
        if insert {
            self.insert_raw(at, text);
            return true;
        }
        let end = end_of(at, text);
        if check && !(self.exists(end) && self.text_between(at, end) == *text) {
            return false;
        }
        self.delete_raw(at, end);
        true
    }

    /// Bỏ toàn bộ lịch sử. `clean`: văn bản đang khớp với file, nên vẫn tính là đã lưu.
    fn forget_history(&mut self, clean: bool) {
        self.undo.clear();
        self.redo.clear();
        // Id nhóm không bao giờ tới `u64::MAX`, nên chỉ lần lưu sau mới hết "chưa lưu".
        self.saved = if clean { None } else { Some(u64::MAX) };
        self.sealed = true;
    }

    fn top_id(&self) -> Option<u64> {
        self.undo.last().map(|group| group.id)
    }

    fn seal(&mut self) {
        self.sealed = true;
    }

    fn place(&mut self, pos: Pos) {
        self.cursor = pos;
        self.desired_col = pos.col;
    }

    /// Xóa vùng chọn và mở một nhóm undo mới loại `kind`.
    fn remove_selection(&mut self, kind: Kind) -> Option<String> {
        let selection = self.selection();
        self.anchor = None;
        let (start, end) = selection?;
        let before = self.cursor;
        let removed = self.delete_raw(start, end);
        self.place(start);
        self.seal();
        self.record(kind, Edit::Delete { at: start, text: removed.clone() }, before, false);
        Some(removed)
    }

    fn insert_text(&mut self, text: &str, kind: Kind) {
        if text.is_empty() {
            return;
        }
        if !self.extra.is_empty() {
            self.edit_carets(|_, at| Some((at, at)), |_, _| text.to_string());
            return;
        }
        // Gõ đè lên vùng chọn: xóa và chèn nằm chung một nhóm undo.
        let replaced = self.remove_selection(kind).is_some();
        let before = self.cursor;
        self.insert_raw(before, text);
        let end = end_of(before, text);
        self.place(end);
        self.record(kind, Edit::Insert { at: before, text: text.to_string() }, before, replaced);
        if kind == Kind::Other || text.chars().any(char::is_whitespace) {
            self.seal();
        }
    }

    /// Ghi thao tác vào nhóm. Gọi sau khi đã đặt con trỏ mới. `join` buộc gộp vào nhóm trên cùng.
    fn record(&mut self, kind: Kind, edit: Edit, before: Pos, join: bool) {
        self.redo.clear();
        let mergeable = join
            || (!self.sealed
                && kind != Kind::Other
                && self.undo.last().is_some_and(|group| group.kind == kind));
        if mergeable {
            let group = self.undo.last_mut().expect("mergeable implies a top group");
            group.edits.push(edit);
            group.after = self.cursor;
        } else {
            self.next_id += 1;
            self.undo.push(Group {
                id: self.next_id,
                kind,
                edits: vec![edit],
                before,
                after: self.cursor,
                from_disk: false,
            });
        }
        self.sealed = false;
    }

    /// Nguyên thủy chèn. `text` có thể chứa '\n'.
    fn insert_raw(&mut self, at: Pos, text: &str) {
        self.revision += 1;
        let line = &mut self.lines[at.line];
        let byte = byte_index(line, at.col);
        if !text.contains('\n') {
            line.insert_str(byte, text);
            return;
        }
        let tail = line.split_off(byte);
        let mut parts = text.split('\n');
        line.push_str(parts.next().unwrap_or_default());
        let mut added: Vec<String> = parts.map(String::from).collect();
        if let Some(last) = added.last_mut() {
            last.push_str(&tail);
        }
        self.lines.splice(at.line + 1..at.line + 1, added);
    }

    fn text_between(&self, start: Pos, end: Pos) -> String {
        let first = &self.lines[start.line];
        if start.line == end.line {
            return first[byte_index(first, start.col)..byte_index(first, end.col)].to_string();
        }
        let mut text = String::from(&first[byte_index(first, start.col)..]);
        for middle in &self.lines[start.line + 1..end.line] {
            text.push('\n');
            text.push_str(middle);
        }
        let last = &self.lines[end.line];
        text.push('\n');
        text.push_str(&last[..byte_index(last, end.col)]);
        text
    }

    /// Nguyên thủy xóa đoạn `[start, end)`. Trả về văn bản đã xóa.
    fn delete_raw(&mut self, start: Pos, end: Pos) -> String {
        self.revision += 1;
        if start.line == end.line {
            let line = &mut self.lines[start.line];
            let from = byte_index(line, start.col);
            let to = byte_index(line, end.col);
            return line.drain(from..to).collect();
        }
        let first = &self.lines[start.line];
        let last = &self.lines[end.line];
        let first_byte = byte_index(first, start.col);
        let last_byte = byte_index(last, end.col);
        let mut removed = String::from(&first[first_byte..]);
        for middle in &self.lines[start.line + 1..end.line] {
            removed.push('\n');
            removed.push_str(middle);
        }
        removed.push('\n');
        removed.push_str(&last[..last_byte]);
        let tail = self.lines[end.line][last_byte..].to_string();
        let head = &mut self.lines[start.line];
        head.truncate(first_byte);
        head.push_str(&tail);
        self.lines.drain(start.line + 1..=end.line);
        removed
    }
}

/// Các bước của một nhóm. Những lần gõ nối nhau thành một bước, để bản cất ra đĩa gọn.
fn steps_of(edits: &[Edit]) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    let mut end = Pos::default();
    for edit in edits {
        let (insert, at, text) = match edit {
            Edit::Insert { at, text } => (true, *at, text),
            Edit::Delete { at, text } => (false, *at, text),
        };
        if insert
            && let Some(last) = steps.last_mut().filter(|last| last.insert && end == at)
        {
            last.text.push_str(text);
        } else {
            steps.push(Step { insert, at, text: text.clone() });
        }
        end = end_of(at, text);
    }
    steps
}

fn char_len(text: &str) -> usize {
    text.chars().count()
}

fn byte_index(text: &str, col: usize) -> usize {
    text.char_indices().nth(col).map_or(text.len(), |(byte, _)| byte)
}

/// Vị trí kết thúc khi chèn `text` tại `at`.
fn end_of(at: Pos, text: &str) -> Pos {
    match text.rfind('\n') {
        None => Pos { line: at.line, col: at.col + char_len(text) },
        Some(index) => Pos {
            line: at.line + text.matches('\n').count(),
            col: char_len(&text[index + 1..]),
        },
    }
}

/// Đầu cụm ký tự đứng trước `col`.
fn left_col(text: &str, col: usize) -> usize {
    if col == 0 {
        return 0;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut at = col - 1;
    while at > 0 && is_combining(chars[at]) {
        at -= 1;
    }
    at
}

/// Cuối cụm ký tự bắt đầu tại `col`.
fn right_col(text: &str, col: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut at = col + 1;
    while at < chars.len() && is_combining(chars[at]) {
        at += 1;
    }
    at.min(chars.len())
}

/// Kẹp `col` vào dòng và lùi về biên cụm để không đứng giữa ký tự tổ hợp.
fn snap(text: &str, col: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut at = col.min(chars.len());
    while at > 0 && at < chars.len() && is_combining(chars[at]) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bộ sinh số giả ngẫu nhiên xorshift, không cần crate ngoài.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// Mô hình tham chiếu đơn giản: không undo, không cụm tổ hợp.
    #[derive(Clone, Debug, PartialEq)]
    struct Model {
        lines: Vec<Vec<char>>,
        line: usize,
        col: usize,
        desired: usize,
        anchor: Option<(usize, usize)>,
    }

    impl Model {
        fn text(&self) -> String {
            self.lines.iter().map(|l| l.iter().collect::<String>()).collect::<Vec<_>>().join("\n")
        }

        /// Xóa vùng chọn nếu khác rỗng. Trả `true` khi đã xóa.
        fn drop_selection(&mut self) -> bool {
            let Some(anchor) = self.anchor.take() else {
                return false;
            };
            let cursor = (self.line, self.col);
            if anchor == cursor {
                return false;
            }
            let (start, end) = (anchor.min(cursor), anchor.max(cursor));
            let tail = self.lines[end.0].split_off(end.1);
            self.lines[start.0].truncate(start.1);
            self.lines[start.0].extend(tail);
            self.lines.drain(start.0 + 1..=end.0);
            (self.line, self.col) = start;
            self.desired = start.1;
            true
        }

        /// Di chuyển như `Document::move_by`. `kind`: 0 trái, 1 phải, 2 lên, 3 xuống.
        fn motion(&mut self, kind: u64, extend: bool) {
            let cursor = (self.line, self.col);
            if extend {
                self.anchor.get_or_insert(cursor);
            } else if let Some(anchor) = self.anchor.take()
                && anchor != cursor
                && kind < 2
            {
                (self.line, self.col) =
                    if kind == 0 { anchor.min(cursor) } else { anchor.max(cursor) };
                self.desired = self.col;
                return;
            }
            match kind {
                0 => self.left(),
                1 => self.right(),
                2 => self.up(),
                _ => self.down(),
            }
        }

        fn insert(&mut self, c: char) {
            self.drop_selection();
            self.lines[self.line].insert(self.col, c);
            self.col += 1;
            self.desired = self.col;
        }

        fn newline(&mut self) {
            self.drop_selection();
            let indent: Vec<char> = self.lines[self.line]
                .iter()
                .take(self.col)
                .take_while(|c| **c == ' ' || **c == '\t')
                .copied()
                .collect();
            let rest = self.lines[self.line].split_off(self.col);
            self.lines.insert(self.line + 1, [indent.clone(), rest].concat());
            self.line += 1;
            self.col = indent.len();
            self.desired = self.col;
        }

        fn backspace(&mut self) {
            if self.drop_selection() {
                return;
            }
            if self.col > 0 {
                self.lines[self.line].remove(self.col - 1);
                self.col -= 1;
            } else if self.line > 0 {
                let current = self.lines.remove(self.line);
                self.line -= 1;
                self.col = self.lines[self.line].len();
                self.lines[self.line].extend(current);
            }
            self.desired = self.col;
        }

        fn delete(&mut self) {
            if self.drop_selection() {
                return;
            }
            if self.col < self.lines[self.line].len() {
                self.lines[self.line].remove(self.col);
            } else if self.line + 1 < self.lines.len() {
                let next = self.lines.remove(self.line + 1);
                self.lines[self.line].extend(next);
            }
        }

        fn left(&mut self) {
            if self.col > 0 {
                self.col -= 1;
            } else if self.line > 0 {
                self.line -= 1;
                self.col = self.lines[self.line].len();
            }
            self.desired = self.col;
        }

        fn right(&mut self) {
            if self.col < self.lines[self.line].len() {
                self.col += 1;
            } else if self.line + 1 < self.lines.len() {
                self.line += 1;
                self.col = 0;
            }
            self.desired = self.col;
        }

        fn up(&mut self) {
            if self.line > 0 {
                self.line -= 1;
                self.col = self.desired.min(self.lines[self.line].len());
            }
        }

        fn down(&mut self) {
            if self.line + 1 < self.lines.len() {
                self.line += 1;
                self.col = self.desired.min(self.lines[self.line].len());
            }
        }
    }

    const ALPHABET: [char; 7] = ['a', 'b', 'x', ' ', 'é', '字', '\t'];

    #[test]
    fn replace_each_is_one_undo_step_and_redo_lands_after_the_first_hit() {
        let mut doc = Document::parse("ab ab ab\nx ab");
        let ranges = [
            (Pos { line: 0, col: 0 }, Pos { line: 0, col: 2 }),
            (Pos { line: 0, col: 3 }, Pos { line: 0, col: 5 }),
            (Pos { line: 0, col: 6 }, Pos { line: 0, col: 8 }),
            (Pos { line: 1, col: 2 }, Pos { line: 1, col: 4 }),
        ];
        assert_eq!(doc.replace_each(&ranges, "Z"), 4);
        assert_eq!(doc.to_text(), "Z Z Z\nx Z");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab ab ab\nx ab", "một lần undo trả lại tất cả");
        assert!(!doc.undo(), "không còn bước nào khác");
        assert!(doc.redo());
        assert_eq!(doc.to_text(), "Z Z Z\nx Z");
        assert_eq!(doc.cursor(), Pos { line: 0, col: 1 });
    }

    #[test]
    fn replace_each_with_empty_list_changes_nothing() {
        let mut doc = Document::parse("abc");
        assert_eq!(doc.replace_each(&[], "Z"), 0);
        assert_eq!(doc.to_text(), "abc");
        assert!(!doc.is_modified());
    }

    #[test]
    fn typing_over_selection_is_one_undo_step() {
        let mut doc = Document::parse("hello world");
        for _ in 0..5 {
            doc.move_by(Motion::Right, true);
        }
        assert_eq!(doc.selected_text().as_deref(), Some("hello"));
        doc.insert_char('X');
        assert_eq!(doc.to_text(), "X world");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "hello world");
        assert_eq!(doc.selection(), None);
        assert!(doc.redo());
        assert_eq!(doc.to_text(), "X world");
    }

    #[test]
    fn cut_select_all_and_multiline_paste_over_selection() {
        let mut doc = Document::parse("ab\ncd\nef");
        doc.goto(Pos { line: 0, col: 1 });
        doc.extend_to(Pos { line: 2, col: 1 });
        assert_eq!(doc.selected_text().as_deref(), Some("b\ncd\ne"));
        doc.insert_paste("Z\nW");
        assert_eq!(doc.to_text(), "aZ\nWf");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab\ncd\nef");
        doc.select_all();
        assert_eq!(doc.cut().as_deref(), Some("ab\ncd\nef"));
        assert_eq!(doc.to_text(), "");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab\ncd\nef");
    }

    #[test]
    fn arrows_without_shift_collapse_to_the_edge() {
        let mut doc = Document::parse("abcdef");
        doc.goto(Pos { line: 0, col: 2 });
        doc.extend_to(Pos { line: 0, col: 4 });
        doc.move_by(Motion::Left, false);
        assert_eq!((doc.cursor().col, doc.selection()), (2, None));
        doc.extend_to(Pos { line: 0, col: 4 });
        doc.move_by(Motion::Right, false);
        assert_eq!((doc.cursor().col, doc.selection()), (4, None));
    }

    #[test]
    fn parse_keeps_lf_and_trailing_newline() {
        for text in ["", "\n", "a", "a\n", "a\n\nb\n\n", "a\nb", "x\r"] {
            assert_eq!(Document::parse(text).to_text(), text, "roundtrip {text:?}");
        }
    }

    #[test]
    fn parse_keeps_crlf() {
        let text = "one\r\ntwo\r\n";
        let doc = Document::parse(text);
        assert_eq!(doc.eol(), Eol::Crlf);
        assert_eq!(doc.line(0), "one");
        assert_eq!(doc.to_text(), text);
    }

    #[test]
    fn lone_cr_stays_in_lf_file() {
        let doc = Document::parse("a\rb\n");
        assert_eq!(doc.eol(), Eol::Lf);
        assert_eq!(doc.line(0), "a\rb");
    }

    #[test]
    fn typing_groups_until_space() {
        let mut doc = Document::parse("");
        for c in "abc def".chars() {
            doc.insert_char(c);
        }
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "abc ");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "");
        assert!(!doc.undo());
    }

    #[test]
    fn movement_and_paste_break_groups() {
        let mut doc = Document::parse("");
        doc.insert_char('a');
        doc.insert_char('b');
        doc.move_left();
        doc.insert_char('c');
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab");
        // Sau undo con trỏ về đúng chỗ trước nhóm, tức sau 'a'.
        doc.insert_paste("XY");
        assert_eq!(doc.to_text(), "aXYb");
        doc.insert_char('z');
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "aXYb");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab");
    }

    #[test]
    fn save_point_clears_modified_after_undo() {
        let mut doc = Document::parse("hello");
        assert!(!doc.is_modified());
        doc.move_end();
        doc.insert_char('!');
        assert!(doc.is_modified());
        doc.mark_saved();
        doc.backspace();
        assert!(doc.is_modified());
        doc.undo();
        assert!(!doc.is_modified());
        doc.redo();
        assert!(doc.is_modified());
    }

    #[test]
    fn newline_keeps_indent() {
        let mut doc = Document::parse("    fn x");
        doc.move_end();
        doc.insert_char('\n');
        doc.insert_char('y');
        assert_eq!(doc.to_text(), "    fn x\n    y");
    }

    #[test]
    fn vietnamese_combining_moves_and_deletes_as_one() {
        // "việt" với dấu nặng và dấu sắc viết theo dạng tổ hợp.
        let text = "vie\u{323}\u{301}t";
        let mut doc = Document::parse(text);
        doc.move_end();
        doc.move_left();
        assert_eq!(doc.cursor().col, 5);
        // Cụm "e" + dấu nặng + dấu sắc đi như một ký tự.
        doc.move_left();
        assert_eq!(doc.cursor().col, 2);
        doc.move_right();
        assert_eq!(doc.cursor().col, 5);
        doc.backspace();
        assert_eq!(doc.to_text(), "vit");
    }

    #[test]
    fn backspace_and_delete_join_lines() {
        let mut doc = Document::parse("ab\ncd");
        doc.goto(Pos { line: 1, col: 0 });
        doc.backspace();
        assert_eq!(doc.to_text(), "abcd");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab\ncd");
        doc.goto(Pos { line: 0, col: 2 });
        doc.delete_forward();
        assert_eq!(doc.to_text(), "abcd");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab\ncd");
    }

    #[test]
    fn undo_restores_cursor_before_group() {
        let mut doc = Document::parse("abc");
        doc.move_end();
        doc.backspace();
        doc.backspace();
        assert_eq!(doc.cursor(), Pos { line: 0, col: 1 });
        doc.undo();
        assert_eq!(doc.cursor(), Pos { line: 0, col: 3 });
    }

    #[test]
    fn crlf_document_writes_crlf_after_edit() {
        let mut doc = Document::parse("a\r\nb\r\n");
        doc.goto(Pos { line: 1, col: 1 });
        doc.insert_char('!');
        assert_eq!(doc.to_text(), "a\r\nb!\r\n");
    }

    #[test]
    fn random_edits_match_model() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut doc = Document::parse("");
        let mut model = Model { lines: vec![Vec::new()], line: 0, col: 0, desired: 0, anchor: None };
        for _ in 0..2_000 {
            match rng.below(9) {
                0..=2 => {
                    let c = ALPHABET[rng.below(ALPHABET.len() as u64) as usize];
                    doc.insert_char(c);
                    model.insert(c);
                }
                3 => {
                    doc.insert_char('\n');
                    model.newline();
                }
                4 => {
                    doc.backspace();
                    model.backspace();
                }
                5 => {
                    doc.delete_forward();
                    model.delete();
                }
                _ => {
                    let kind = rng.below(4);
                    let extend = rng.below(3) == 0;
                    let motion = [Motion::Left, Motion::Right, Motion::Up, Motion::Down][kind as usize];
                    doc.move_by(motion, extend);
                    model.motion(kind, extend);
                }
            }
            assert_eq!(doc.to_text(), model.text());
            assert_eq!(doc.cursor(), Pos { line: model.line, col: model.col });
        }
    }

    fn random_step(rng: &mut Rng, doc: &mut Document) {
        match rng.below(14) {
            10 => doc.move_by([Motion::Left, Motion::Up][rng.below(2) as usize], true),
            11 => doc.move_by([Motion::Right, Motion::Down, Motion::End][rng.below(3) as usize], true),
            12 => {
                doc.cut();
            }
            13 if rng.below(8) == 0 => doc.select_all(),
            0..=3 => {
                let c = ['a', ' ', 'é', '\u{301}', '字', '\n'][rng.below(6) as usize];
                doc.insert_char(c);
            }
            4 => doc.insert_paste("p\r\nq"),
            5 => doc.backspace(),
            6 => doc.delete_forward(),
            7 => doc.move_left(),
            8 => doc.move_home(),
            _ => {
                doc.insert_indent("    ");
            }
        }
    }

    #[test]
    fn random_undo_redo_restores_initial_and_final_states() {
        let mut rng = Rng(0xD1B5_4A32_D192_ED03);
        let initial = "start\nline two";
        let mut doc = Document::parse(initial);
        for _ in 0..2_000 {
            match rng.below(6) {
                0 => {
                    doc.undo();
                }
                1 => {
                    doc.redo();
                }
                _ => random_step(&mut rng, &mut doc),
            }
        }
        let final_text = doc.to_text();
        while doc.undo() {}
        assert_eq!(doc.to_text(), initial);
        assert!(!doc.is_modified());
        while doc.redo() {}
        assert_eq!(doc.to_text(), final_text);
    }

    /// Đóng rồi mở lại ở một thời điểm bất kỳ vẫn hoàn tác về đầu và làm lại tới cuối.
    #[test]
    fn random_history_survives_a_reopen() {
        let initial = "start\nline two";
        for seed in 1..40 {
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (seed * 7919));
            let mut doc = Document::parse(initial);
            for _ in 0..200 {
                random_step(&mut rng, &mut doc);
            }
            for _ in 0..rng.below(8) {
                doc.undo();
            }
            let mut again = Document::parse(&doc.to_text());
            assert!(again.restore_history(doc.history(usize::MAX)), "{seed}");
            while doc.redo() {}
            while again.undo() {}
            assert_eq!(again.to_text(), initial, "{seed}");
            while again.redo() {}
            assert_eq!(again.to_text(), doc.to_text(), "{seed}");
        }
    }

    #[test]
    fn undo_back_to_save_point_clears_modified() {
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        let mut doc = Document::parse("base\n");
        for _ in 0..500 {
            random_step(&mut rng, &mut doc);
        }
        doc.mark_saved();
        let saved = doc.to_text();
        for _ in 0..500 {
            random_step(&mut rng, &mut doc);
        }
        while doc.is_modified() && doc.undo() {}
        assert!(!doc.is_modified());
        assert_eq!(doc.to_text(), saved);
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    fn at(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }

    #[test]
    fn several_edits_keep_the_cursor_on_its_text_and_undo_together() {
        let mut document = Document::parse("fn a() {\n    b\n}");
        document.goto(at(1, 5));
        let edits = [(at(0, 0), at(0, 0), "use x;\n".to_string()), (at(1, 4), at(1, 5), "bee".to_string())];
        assert!(document.apply_edits(&edits));
        assert_eq!(document.to_text(), "use x;\nfn a() {\n    bee\n}");
        assert_eq!(document.cursor(), at(2, 7));
        assert!(document.undo());
        assert_eq!(document.to_text(), "fn a() {\n    b\n}");
    }

    #[test]
    fn overlapping_or_outside_edits_change_nothing() {
        let mut document = Document::parse("abc");
        let overlap = [(at(0, 0), at(0, 2), "x".to_string()), (at(0, 1), at(0, 3), "y".to_string())];
        assert!(!document.apply_edits(&overlap));
        assert!(!document.apply_edits(&[(at(3, 0), at(3, 0), "z".to_string())]));
        assert_eq!(document.to_text(), "abc");
        assert!(!document.is_modified());
    }
}

#[cfg(test)]
mod comment_and_word_tests {
    use super::*;

    fn at(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }

    #[test]
    fn comment_goes_at_the_least_indent_and_comes_off_again() {
        let mut document = Document::parse("fn a() {\n    let x = 1;\n\n    let y = 2;\n}");
        document.select_all();
        assert!(document.toggle_comment("//"));
        assert_eq!(document.to_text(), "// fn a() {\n//     let x = 1;\n\n//     let y = 2;\n// }");
        assert!(document.toggle_comment("//"));
        assert_eq!(document.to_text(), "fn a() {\n    let x = 1;\n\n    let y = 2;\n}");
        assert!(document.undo());
        assert!(document.to_text().starts_with("// fn a"));
    }

    #[test]
    fn a_mixed_selection_is_commented_not_uncommented() {
        let mut document = Document::parse("// a\nb");
        document.select_all();
        assert!(document.toggle_comment("//"));
        assert_eq!(document.to_text(), "// // a\n// b");
    }

    #[test]
    fn a_selection_ending_at_column_zero_skips_its_last_line() {
        let mut document = Document::parse("a\nb\nc");
        document.goto(at(0, 0));
        document.extend_to(at(2, 0));
        assert!(document.toggle_comment("#"));
        assert_eq!(document.to_text(), "# a\n# b\nc");
    }

    #[test]
    fn empty_prefix_or_only_blank_lines_change_nothing() {
        let mut document = Document::parse("   \n");
        assert!(!document.toggle_comment("//"));
        assert!(!Document::parse("x").toggle_comment(""));
        assert_eq!(document.to_text(), "   \n");
    }

    #[test]
    fn word_motions_stop_at_word_and_symbol_edges() {
        let mut document = Document::parse("foo_bar, baz");
        document.goto(at(0, 12));
        document.move_by(Motion::WordLeft, false);
        assert_eq!(document.cursor(), at(0, 9));
        // Từ 9 lùi qua khoảng trắng rồi tới dấu phẩy.
        document.move_by(Motion::WordLeft, false);
        assert_eq!(document.cursor(), at(0, 7));
        document.move_by(Motion::WordLeft, false);
        assert_eq!(document.cursor(), at(0, 0));
        document.move_by(Motion::WordRight, false);
        assert_eq!(document.cursor(), at(0, 7));
        document.move_by(Motion::WordRight, false);
        assert_eq!(document.cursor(), at(0, 8));
        document.move_by(Motion::WordRight, false);
        assert_eq!(document.cursor(), at(0, 12));
    }

    #[test]
    fn word_motions_cross_lines_and_select_with_shift() {
        let mut document = Document::parse("ab\ncd");
        document.goto(at(1, 0));
        document.move_by(Motion::WordLeft, false);
        assert_eq!(document.cursor(), at(0, 2));
        document.move_by(Motion::WordRight, true);
        assert_eq!(document.selected_text().as_deref(), Some("\n"));
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;

    #[test]
    fn a_selection_is_wrapped_then_unwrapped() {
        let mut document = Document::parse("body {}");
        document.goto(Pos { line: 0, col: 0 });
        document.extend_to(Pos { line: 0, col: 7 });
        assert!(document.toggle_block("/*", "*/"));
        assert_eq!(document.to_text(), "/*body {}*/");
        document.select_all();
        assert!(document.toggle_block("/*", "*/"));
        assert_eq!(document.to_text(), "body {}");
    }

    #[test]
    fn without_a_selection_the_line_text_is_wrapped_and_blank_lines_are_left() {
        let mut document = Document::parse("  <p>hi</p>  ");
        assert!(document.toggle_block("<!--", "-->"));
        assert_eq!(document.to_text(), "  <!--<p>hi</p>-->  ");
        assert!(!Document::parse("   ").toggle_block("<!--", "-->"));
    }
}

#[cfg(test)]
mod line_cut_tests {
    use super::*;

    fn cut_at(text: &str, line: usize, col: usize) -> (Document, Option<String>) {
        let mut document = Document::parse(text);
        document.goto(Pos { line, col });
        let cut = document.cut_line();
        (document, cut)
    }

    #[test]
    fn a_line_is_cut_whole_wherever_it_is_and_one_undo_brings_it_back() {
        for (text, line, left, cursor) in [
            ("một\nhai\nba", 1, "một\nba", Pos { line: 1, col: 2 }),
            ("một\nhai\nba", 2, "một\nhai", Pos { line: 1, col: 2 }),
            ("một", 0, "", Pos { line: 0, col: 0 }),
        ] {
            let (mut document, cut) = cut_at(text, line, 2);
            assert_eq!(cut.unwrap(), format!("{}\n", text.split('\n').nth(line).unwrap()));
            assert_eq!((document.to_text().as_str(), document.cursor()), (left, cursor));
            assert!(document.undo());
            assert_eq!((document.to_text().as_str(), document.cursor()), (text, Pos { line, col: 2 }));
            assert!(document.redo());
            assert_eq!((document.to_text().as_str(), document.cursor()), (left, cursor));
        }
        assert_eq!(cut_at("", 0, 0).1, None);
    }

    #[test]
    fn a_pasted_line_goes_above_and_does_not_split_the_current_one() {
        let mut document = Document::parse("abcd");
        document.goto(Pos { line: 0, col: 2 });
        document.paste_line("x\n");
        assert_eq!(document.to_text(), "x\nabcd");
        assert_eq!(document.cursor(), Pos { line: 1, col: 2 });
    }

    #[test]
    fn a_word_motion_with_a_selection_starts_from_the_cursor() {
        let mut document = Document::parse("ab cd ef");
        document.goto(Pos { line: 0, col: 3 });
        document.extend_to(Pos { line: 0, col: 5 });
        document.move_by(Motion::WordLeft, false);
        assert_eq!((document.cursor().col, document.selection()), (3, None));
    }

    #[test]
    fn a_read_only_document_refuses_every_change_and_undo() {
        let mut doc = Document::parse("abc\ndef\n");
        doc.insert_char('k');
        doc.select_all();
        doc.set_read_only(true);
        assert!(doc.is_read_only());
        let before = (doc.to_text(), doc.revision());
        let at = |line, col| Pos { line, col };
        doc.insert_char('x');
        doc.insert_indent("  ");
        doc.insert_newline();
        doc.insert_paste("p");
        doc.backspace();
        doc.delete_forward();
        doc.paste_line("línea\n");
        assert_eq!(doc.cut(), None);
        assert_eq!(doc.cut_line(), None);
        assert_eq!(doc.replace_each(&[(at(0, 0), at(0, 1))], "Z"), 0);
        assert!(!doc.toggle_comment("//"));
        assert!(!doc.toggle_block("/*", "*/"));
        assert!(!doc.apply_edits(&[(at(0, 0), at(0, 0), "q".into())]));
        assert!(!doc.undo(), "hoàn tác cũng bị chặn");
        assert!(!doc.redo());
        assert_eq!((doc.to_text(), doc.revision()), before);
        doc.set_read_only(false);
        doc.insert_char('y');
        assert!(doc.to_text().starts_with('y'), "tắt chỉ đọc thì sửa lại được");
    }

    #[test]
    fn a_word_is_found_for_vietnamese_decomposed_and_underscores_but_not_for_emoji_or_spaces() {
        // "tiếng" dạng tổ hợp (e + dấu mũ + dấu sắc), rồi dấu cách, "a_b", emoji.
        let text = "tie\u{302}\u{301}ng a_b 😀";
        let doc = Document::parse(text);
        let at = |col| Pos { line: 0, col };
        assert_eq!(doc.word_at(at(1)), Some((at(0), at(7))), "từ tiếng Việt dạng tổ hợp (7 ký tự) là một từ");
        assert_eq!(doc.word_at(at(9)), Some((at(8), at(11))), "a_b là một từ");
        assert_eq!(doc.word_at(at(7)), None, "dấu cách không phải từ");
        assert_eq!(doc.word_at(at(12)), None, "emoji không phải từ");
        assert_eq!(doc.word_at(Pos { line: 9, col: 0 }), None);
    }
}

#[cfg(test)]
mod select_word_tests {
    use super::*;

    #[test]
    fn double_click_selects_the_word_and_a_space_only_moves_the_cursor() {
        let mut doc = Document::parse("alpha beta");
        doc.select_word(Pos { line: 0, col: 7 });
        assert_eq!(doc.selected_text().as_deref(), Some("beta"));
        doc.select_word(Pos { line: 0, col: 5 });
        assert_eq!(doc.selected_text(), None);
        assert_eq!(doc.cursor(), Pos { line: 0, col: 5 });
    }
}

#[cfg(test)]
mod multi_caret_tests {
    use super::*;

    fn at(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }

    /// Đặt con trỏ chính và thêm các con trỏ phụ cho các vị trí `others`.
    fn with_carets(doc: &mut Document, main: Pos, others: &[Pos]) {
        doc.goto(main);
        for pos in others {
            doc.extra.push(Caret { cursor: *pos, anchor: None, desired_col: pos.col });
        }
        doc.merge_carets();
    }

    #[test]
    fn typing_goes_to_every_caret_and_one_undo_restores_all() {
        let mut doc = Document::parse("ab\ncd\n");
        with_carets(&mut doc, at(0, 1), &[at(1, 1)]);
        doc.insert_char('X');
        assert_eq!(doc.to_text(), "aXb\ncXd\n");
        assert_eq!(doc.cursor(), at(0, 2));
        assert_eq!(doc.extra_carets()[0].cursor, at(1, 2));
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "ab\ncd\n");
    }

    #[test]
    fn backspace_and_delete_work_per_caret() {
        let mut doc = Document::parse("abc\nxyz\n");
        with_carets(&mut doc, at(0, 1), &[at(1, 2)]);
        doc.backspace();
        assert_eq!(doc.to_text(), "bc\nxz\n");
        assert_eq!(doc.cursor(), at(0, 0));
        assert_eq!(doc.extra_carets()[0].cursor, at(1, 1));
        doc.delete_forward();
        assert_eq!(doc.to_text(), "c\nx\n");
    }

    #[test]
    fn enter_keeps_each_lines_indent() {
        let mut doc = Document::parse("  a\n  b\n");
        with_carets(&mut doc, at(0, 3), &[at(1, 3)]);
        doc.insert_newline();
        assert_eq!(doc.to_text(), "  a\n  \n  b\n  \n");
        assert_eq!(doc.cursor(), at(1, 2));
        assert_eq!(doc.extra_carets()[0].cursor, at(3, 2));
    }

    #[test]
    fn selections_are_replaced_together_and_restored_by_one_undo() {
        let mut doc = Document::parse("foo bar foo\n");
        doc.select_ranges(&[(at(0, 0), at(0, 3)), (at(0, 8), at(0, 11))]);
        assert_eq!(doc.extra_carets().len(), 1);
        doc.insert_char('Z');
        assert_eq!(doc.to_text(), "Z bar Z\n");
        assert!(doc.undo());
        assert_eq!(doc.to_text(), "foo bar foo\n");
    }

    #[test]
    fn selected_text_joins_every_selection() {
        let mut doc = Document::parse("foo bar foo\n");
        doc.select_ranges(&[(at(0, 0), at(0, 3)), (at(0, 8), at(0, 11))]);
        assert_eq!(doc.selected_text().as_deref(), Some("foo\nfoo"));
        assert_eq!(doc.cut().as_deref(), Some("foo\nfoo"));
        assert_eq!(doc.to_text(), " bar \n");
    }

    #[test]
    fn add_caret_below_then_move_moves_all_and_goto_collapses() {
        let mut doc = Document::parse("abc\nabc\nabc\n");
        doc.goto(at(0, 1));
        doc.add_caret(true);
        doc.add_caret(true);
        assert_eq!(doc.extra_carets().len(), 2);
        doc.move_by(Motion::Right, false);
        assert_eq!(doc.cursor(), at(0, 2));
        assert_eq!(doc.extra_carets()[1].cursor, at(2, 2));
        doc.goto(doc.cursor());
        assert!(doc.extra_carets().is_empty());
    }

    #[test]
    fn carets_that_meet_are_merged_and_the_limit_holds() {
        let mut doc = Document::parse("abc\n");
        with_carets(&mut doc, at(0, 1), &[at(0, 1), at(0, 1)]);
        assert!(doc.extra_carets().is_empty());
        let many: Vec<(Pos, Pos)> = (0..3).map(|col| (at(0, col), at(0, col + 1))).collect();
        doc.select_ranges(&many);
        assert_eq!(doc.extra_carets().len(), 2);
    }

    #[test]
    fn carets_stay_sorted_and_adding_past_the_limit_drops_none() {
        let mut doc = Document::parse(&"ab\n".repeat(MAX_CARETS + 10));
        doc.goto(at(5, 0));
        doc.add_caret(true);
        doc.add_caret(false);
        let lines: Vec<usize> = doc.extra_carets().iter().map(|caret| caret.cursor.line).collect();
        assert_eq!(lines, [4, 6]);
        let all: Vec<(Pos, Pos)> = (5..MAX_CARETS + 5).map(|line| (at(line, 0), at(line, 1))).collect();
        doc.select_ranges(&all);
        let before = doc.extra_carets().to_vec();
        assert_eq!(before.len() + 1, MAX_CARETS);
        doc.add_caret(false);
        assert_eq!(doc.extra_carets(), before);
    }

    #[test]
    fn add_caret_stops_at_the_last_line() {
        let mut doc = Document::parse("abc\n");
        doc.goto(at(0, 1));
        doc.add_caret(true);
        assert!(doc.extra_carets().is_empty());
    }

    #[test]
    fn duplicate_copies_the_line_below_and_the_selection_after_itself() {
        let mut doc = Document::parse("một\nhai");
        doc.goto(at(1, 2));
        assert!(doc.duplicate());
        assert_eq!((doc.to_text().as_str(), doc.cursor()), ("một\nhai\nhai", at(2, 2)));
        doc.undo();
        assert_eq!((doc.to_text().as_str(), doc.cursor()), ("một\nhai", at(1, 2)));
        doc.redo();
        assert_eq!(doc.cursor(), at(2, 2));

        let mut doc = Document::parse("ab cd\nef\n");
        doc.goto(at(0, 3));
        doc.extend_to(at(1, 1));
        doc.duplicate();
        assert_eq!(doc.to_text(), "ab cd\necd\nef\n");
        assert_eq!(doc.selected_text().as_deref(), Some("cd\ne"));
        assert_eq!(doc.cursor(), at(2, 1));

        doc.set_read_only(true);
        assert!(!doc.duplicate());
        assert_eq!(doc.to_text(), "ab cd\necd\nef\n");
    }

    #[test]
    fn duplicate_with_many_carets_copies_each_line_once_and_undoes_in_one_step() {
        let mut doc = Document::parse("ab\ncd\nef");
        with_carets(&mut doc, at(2, 1), &[at(0, 0), at(0, 2)]);
        doc.duplicate();
        assert_eq!(doc.to_text(), "ab\nab\ncd\nef\nef");
        assert_eq!(doc.cursor(), at(4, 1));
        assert_eq!(doc.extra_carets().iter().map(|c| c.cursor).collect::<Vec<_>>(), [at(1, 0), at(1, 2)]);
        doc.undo();
        assert_eq!(doc.to_text(), "ab\ncd\nef");

        // Hai đoạn chọn trên cùng một dòng: đoạn sau bị đoạn trước đẩy đi.
        let mut doc = Document::parse("ab cd");
        doc.select_ranges(&[(at(0, 0), at(0, 2)), (at(0, 3), at(0, 5))]);
        doc.duplicate();
        assert_eq!(doc.to_text(), "abab cdcd");
        assert_eq!(doc.selected_text().as_deref(), Some("ab\ncd"));
        assert_eq!((doc.cursor(), doc.extra_carets()[0].cursor), (at(0, 4), at(0, 9)));
    }

    #[test]
    fn next_same_takes_the_word_then_each_whole_word_and_wraps() {
        let mut doc = Document::parse("total x\n$total = $totalTax + total;\nTotal");
        doc.goto(at(1, 6));
        assert_eq!(doc.select_next_same(), NextSame::Selected);
        assert_eq!(doc.selection(), Some((at(1, 1), at(1, 6))));
        assert_eq!(doc.select_next_same(), NextSame::Selected);
        assert_eq!(doc.selection(), Some((at(1, 21), at(1, 26))), "bỏ qua totalTax");
        assert_eq!(doc.select_next_same(), NextSame::Selected);
        assert_eq!(doc.selection(), Some((at(0, 0), at(0, 5))), "vòng về đầu");
        assert_eq!(doc.select_next_same(), NextSame::None);
        doc.insert_paste("sum");
        assert_eq!(doc.to_text(), "sum x\n$sum = $totalTax + sum;\nTotal");
        doc.undo();
        assert_eq!(doc.to_text(), "total x\n$total = $totalTax + total;\nTotal");
    }

    #[test]
    fn next_same_finds_parts_of_words_accents_and_matches_before_it_on_the_line() {
        let mut doc = Document::parse("ếto ếto ếtox");
        doc.goto(at(0, 5));
        doc.extend_to(at(0, 7));
        for want in [at(0, 9), at(0, 1)] {
            assert_eq!(doc.select_next_same(), NextSame::Selected);
            assert_eq!(doc.selection().unwrap().0, want);
        }
        assert_eq!(doc.select_next_same(), NextSame::None);

        let mut doc = Document::parse("a = b");
        doc.goto(at(0, 2));
        assert_eq!(doc.select_next_same(), NextSame::None);
        assert_eq!(Document::parse("").select_next_same(), NextSame::None);
    }

    #[test]
    fn next_same_stops_at_the_limit() {
        let mut doc = Document::parse(&"ab\n".repeat(MAX_CARETS + 5));
        for _ in 0..MAX_CARETS {
            assert_eq!(doc.select_next_same(), NextSame::Selected);
        }
        assert_eq!(doc.select_next_same(), NextSame::Full);
        assert_eq!(doc.extra_carets().len() + 1, MAX_CARETS);
    }

    #[test]
    fn history_survives_a_reopen_and_goes_back_to_the_first_text() {
        let mut doc = Document::parse("một\nhai\n");
        for c in "abc d".chars() {
            doc.insert_char(c);
        }
        doc.insert_newline();
        doc.backspace();
        doc.goto(at(0, 0));
        doc.add_caret(true);
        doc.insert_paste("x\ny");
        doc.duplicate();
        doc.undo();
        doc.mark_saved();
        let text = doc.to_text();
        let mut again = Document::parse(&text);
        assert!(again.restore_history(doc.history(1_000_000)));
        assert!(!again.is_modified());
        assert!(again.redo(), "làm lại cũng còn");
        assert!(again.undo());
        assert!(!again.is_modified(), "về đúng bản đã lưu");
        while again.undo() {}
        assert_eq!(again.to_text(), "một\nhai\n");
        assert!(again.is_modified());
        while again.redo() {}
        doc.redo();
        assert_eq!(again.to_text(), doc.to_text());
    }

    #[test]
    fn history_keeps_the_shape_of_the_last_line_and_the_line_ending() {
        let mut doc = Document::parse("a");
        doc.move_end();
        doc.insert_newline();
        let mut again = Document::parse(&doc.to_text());
        assert!(again.restore_history(doc.history(1_000)));
        assert_eq!(again.to_text(), "a\n");
        again.undo();
        assert_eq!(again.to_text(), "a");

        let mut doc = Document::parse("a\r\nb");
        doc.select_all();
        doc.insert_paste("một dòng");
        let mut again = Document::parse(&doc.to_text());
        assert!(again.restore_history(doc.history(1_000)));
        again.undo();
        assert_eq!(again.to_text(), "a\r\nb");
    }

    #[test]
    fn a_history_that_does_not_fit_is_refused_and_the_text_stays() {
        let mut doc = Document::parse("abc");
        doc.move_end();
        doc.insert_paste("de\nf");
        let good = doc.history(1_000_000);
        let mut other = Document::parse("abcXe\nf");
        other.restore_history(good.clone());
        assert!(!other.undo(), "chữ ở đó không phải chữ đã chèn");
        assert_eq!((other.to_text().as_str(), other.is_modified()), ("abcXe\nf", false));
        let mut far = good.clone();
        far.undo[0].steps[0].at = Pos { line: 9, col: usize::MAX };
        let mut cursor = good.clone();
        cursor.undo[0].before = at(7, 0);
        for bad in [far, cursor, History::default()] {
            let mut same = Document::parse("abcde\nf");
            same.restore_history(bad);
            assert!(!same.undo());
            assert_eq!(same.to_text(), "abcde\nf");
        }
        // Bước cuối đúng, bước trước nó sai: phần đã hoàn tác trong nhóm được trả lại, và chữ chưa lưu vẫn tính là chưa lưu.
        let mut half = good;
        half.undo[0].steps.insert(0, Step { insert: true, at: at(0, 0), text: "zz".into() });
        let mut same = Document::parse("abcde\nf");
        same.restore_history(half);
        same.insert_char('!');
        assert!(same.undo(), "bước vừa gõ vẫn hoàn tác được");
        same.redo();
        same.undo();
        same.insert_char('?');
        same.undo();
        assert!(!same.undo());
        assert_eq!((same.to_text().as_str(), same.is_modified()), ("abcde\nf", false));
        same.insert_char('n');
        assert!(same.is_modified());
    }

    #[test]
    fn history_drops_the_oldest_steps_past_the_limit() {
        let mut doc = Document::parse("");
        for _ in 0..10 {
            doc.insert_paste(&"x".repeat(100));
        }
        let kept = doc.history(500);
        assert_eq!(kept.undo.len(), 2);
        let mut again = Document::parse(&doc.to_text());
        assert!(again.restore_history(kept));
        while again.undo() {}
        assert_eq!(again.to_text().len(), 800);
    }
}
