//! Danh sách gợi ý đang mở. Gõ thì lọc tại chỗ; chỉ hỏi lại server khi danh sách nó gửi chưa đủ.

use std::collections::HashSet;

use super::domain::{Completion, is_name, name_start, rank};
use crate::document::domain::text::{Document, Pos};
use crate::document::service::tabs::TabId;
use crate::engine::{DirectoryReader, DocumentStore};
use crate::file_view::domain::{Tok, ViewKind, tokenize};
use crate::language::domain::TextEdit;
use crate::language::service::Languages;
use crate::service::session::Session;

/// Số mục hiện nhiều nhất. Gõ thêm một chữ là lọc được, nên không cần nhiều hơn.
const MAX_SHOWN: usize = 200;

/// Dấu mở danh sách của một số server nhưng ở đây thì không: sau chúng người dùng thường gõ tiếp hoặc xuống dòng.
const NOT_TRIGGERS: &str = " ([{,*";

struct Open {
    tab: TabId,
    /// Văn bản và con trỏ sau lần gõ gần nhất. Khác đi nghĩa là việc khác đã xen vào.
    revision: u64,
    cursor: Pos,
    /// Đầu của tên đang gõ.
    start: Pos,
    /// Con trỏ lúc hỏi danh sách đang giữ, và lúc hỏi lần gần nhất.
    asked: Pos,
    asking: Pos,
    waiting: bool,
    incomplete: bool,
    /// Người dùng tự mở bằng phím.
    manual: bool,
    /// Mở vì vừa gõ dấu như `.`, nên xóa về tới dấu đó vẫn còn mở.
    after_sign: bool,
    /// Không có server: chỉ có gợi ý app tự biết.
    alone: bool,
    /// Mục của server, rồi mục app tự biết mà server không có.
    items: Vec<Completion>,
    /// Số mục của server ở đầu `items`.
    from_server: usize,
    /// Chỉ số trong `items`, mục khớp nhất đứng đầu.
    shown: Vec<usize>,
    selected: usize,
    moved: bool,
}

/// Mục đã chèn, đang chờ server gửi dòng import.
struct Importing {
    tab: TabId,
    line: usize,
    /// Các dòng phía trên lúc chèn. Chúng đổi thì vị trí của dòng import không còn đúng.
    above: String,
}

#[derive(Default)]
pub struct Completing {
    open: Option<Open>,
    importing: Option<Importing>,
}

fn above(document: &Document, line: usize) -> String {
    (0..line).map(|index| document.line(index).to_string() + "\n").collect()
}

fn slice(line: &str, from: usize, to: usize) -> String {
    line.chars().skip(from).take(to.saturating_sub(from)).collect()
}

fn plain(edits: &[TextEdit]) -> Vec<(Pos, Pos, String)> {
    let mut list: Vec<(Pos, Pos, String)> = edits.iter().map(|edit| (edit.start, edit.end, edit.text.clone())).collect();
    // Giữ thứ tự của các đoạn cùng chỗ.
    list.sort_by_key(|(start, _, _)| *start);
    list
}

impl Open {
    fn fits<S: DocumentStore + DirectoryReader>(&self, bench: &Session<S>) -> bool {
        let document = bench.editor().document();
        bench.tabs().active().id() == self.tab && document.revision() == self.revision && document.cursor() == self.cursor
    }

    /// Đoạn của văn bản hiện tại mà mục này thay.
    fn range(&self, item: &Completion) -> (Pos, Pos) {
        let (start, end) = match item.range {
            Some((start, end)) if start.line == self.cursor.line && start <= self.cursor => {
                (start, self.cursor.col + end.col.saturating_sub(self.asked.col))
            }
            _ => (self.start, self.cursor.col),
        };
        (start, Pos { line: self.cursor.line, col: end })
    }

    /// Bỏ mục app tự biết của lần gõ trước, thêm mục của chữ đang gõ.
    fn add_local(&mut self, list: Vec<Completion>) {
        self.items.truncate(self.from_server);
        let known: HashSet<&str> = self.items.iter().map(|item| item.label.as_str()).collect();
        let list: Vec<Completion> = list.into_iter().filter(|item| !known.contains(item.label.as_str())).collect();
        self.items.extend(list);
    }

    fn filter(&mut self, document: &Document) {
        let line = document.line(self.cursor.line);
        let keep = self.shown.get(self.selected).filter(|_| self.moved).map(|&at| self.items[at].label.clone());
        let mut found: Vec<(u8, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(at, item)| Some((rank(&slice(line, self.range(item).0.col, self.cursor.col), &item.filter)?, at)))
            .collect();
        found.sort_by(|a, b| {
            let (x, y) = (&self.items[a.1], &self.items[b.1]);
            (a.0, &x.sort, &x.label).cmp(&(b.0, &y.sort, &y.label))
        });
        found.truncate(MAX_SHOWN);
        self.shown = found.into_iter().map(|(_, at)| at).collect();
        self.selected = keep.and_then(|label| self.shown.iter().position(|&at| self.items[at].label == label)).unwrap_or(0);
    }
}

impl Completing {
    pub fn close(&mut self) {
        self.open = None;
    }

    /// Đang mở, kể cả khi còn chờ server.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Có mục để hiện và để nhận phím mũi tên, Enter, Tab.
    pub fn is_visible(&self) -> bool {
        self.open.as_ref().is_some_and(|open| !open.shown.is_empty())
    }

    pub fn len(&self) -> usize {
        self.open.as_ref().map_or(0, |open| open.shown.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<&Completion> {
        let open = self.open.as_ref()?;
        open.items.get(*open.shown.get(index)?)
    }

    pub fn selected(&self) -> usize {
        self.open.as_ref().map_or(0, |open| open.selected)
    }

    /// Số ký tự đã gõ của tên, để đặt danh sách thẳng đầu tên.
    pub fn typed_len(&self) -> usize {
        self.open.as_ref().map_or(0, |open| open.cursor.col - open.start.col)
    }

    pub fn step(&mut self, by: isize) {
        if let Some(open) = &mut self.open {
            open.selected = open.selected.saturating_add_signed(by).min(open.shown.len().saturating_sub(1));
            open.moved = true;
        }
    }

    pub fn select(&mut self, index: usize) {
        if let Some(open) = &mut self.open {
            open.selected = index.min(open.shown.len().saturating_sub(1));
        }
    }

    /// Đóng nếu văn bản, con trỏ hoặc tab đã đổi ngoài việc gõ.
    pub fn check<S: DocumentStore + DirectoryReader>(&mut self, bench: &Session<S>) {
        if self.open.as_ref().is_some_and(|open| !open.fits(bench)) {
            self.open = None;
        }
    }

    /// Vừa gõ `text` vào văn bản.
    pub fn typed<S: DocumentStore + DirectoryReader>(&mut self, bench: &Session<S>, languages: &mut Languages, text: &str) {
        let Some(last) = text.chars().last() else {
            return;
        };
        let document = bench.editor().document();
        let cursor = document.cursor();
        let line = document.line(cursor.line);
        if !writable(bench) || line.chars().nth(cursor.col.wrapping_sub(1)) != Some(last) {
            return self.close();
        }
        let start = Pos { line: cursor.line, col: name_start(line, cursor.col) };
        let tab = bench.tabs().active().id();
        if let Some(open) = &mut self.open
            && open.tab == tab
            && open.start == start
            && is_name(last)
        {
            return self.refresh(bench, languages);
        }
        self.close();
        let kind = tokenize(bench.lang(), line).get(cursor.col - 1).copied();
        if kind == Some(Tok::Comment) {
            return;
        }
        if is_name(last) {
            let number = line.chars().nth(start.col).is_some_and(char::is_numeric);
            if !number && kind != Some(Tok::Str) {
                self.ask(bench, languages, None, false);
            }
        } else if !NOT_TRIGGERS.contains(last)
            && bench.editor().path().is_some_and(|path| languages.triggers(path).contains(&last))
            && completes_sign(line, cursor.col, last)
        {
            self.ask(bench, languages, Some(last), false);
        }
    }

    /// Vừa xóa một ký tự trước con trỏ.
    pub fn erased<S: DocumentStore + DirectoryReader>(&mut self, bench: &Session<S>, languages: &mut Languages) {
        let cursor = bench.editor().document().cursor();
        let inside = self.open.as_ref().is_some_and(|open| {
            cursor.line == open.start.line && (cursor.col > open.start.col || (cursor.col == open.start.col && open.after_sign))
        });
        if inside { self.refresh(bench, languages) } else { self.close() }
    }

    /// Chữ đang gõ vừa đổi: lọc lại, và hỏi thêm nếu server nói danh sách chưa đủ.
    fn refresh<S: DocumentStore + DirectoryReader>(&mut self, bench: &Session<S>, languages: &mut Languages) {
        let Some(open) = &mut self.open else {
            return;
        };
        let document = bench.editor().document();
        open.revision = document.revision();
        open.cursor = document.cursor();
        open.moved = false;
        if let Some(path) = bench.editor().path() {
            open.add_local(languages.local_completions(document, path, open.cursor));
        }
        open.filter(document);
        if open.incomplete && !open.waiting {
            self.again(bench, languages);
        }
    }

    fn again<S: DocumentStore + DirectoryReader>(&mut self, bench: &Session<S>, languages: &mut Languages) {
        if let (Some(open), Some(path)) = (&mut self.open, bench.editor().path()) {
            open.waiting = languages.complete(&bench.documents(), path, open.cursor, None);
            open.asking = open.cursor;
        }
    }

    /// Danh sách đang hiện mà không có server.
    pub fn is_alone(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.alone)
    }

    /// Hiện gợi ý app tự biết và hỏi server tại con trỏ. `false` khi không có cả hai.
    pub fn ask<S: DocumentStore + DirectoryReader>(
        &mut self,
        bench: &Session<S>,
        languages: &mut Languages,
        sign: Option<char>,
        manual: bool,
    ) -> bool {
        self.close();
        let Some(path) = bench.editor().path() else {
            return false;
        };
        let document = bench.editor().document();
        let cursor = document.cursor();
        if !writable(bench) {
            return false;
        }
        let asked = languages.complete(&bench.documents(), path, cursor, sign);
        let local = languages.local_completions(document, path, cursor);
        if !asked && local.is_empty() {
            return false;
        }
        let mut open = Open {
            tab: bench.tabs().active().id(),
            revision: document.revision(),
            cursor,
            start: Pos { line: cursor.line, col: name_start(document.line(cursor.line), cursor.col) },
            asked: cursor,
            asking: cursor,
            waiting: asked,
            incomplete: false,
            alone: !asked,
            manual,
            after_sign: sign.is_some() || manual,
            items: local,
            from_server: 0,
            shown: Vec::new(),
            selected: 0,
            moved: false,
        };
        open.filter(document);
        self.open = Some(open);
        true
    }

    /// Nhận trả lời của server. `true` khi người dùng tự mở mà không có gì để gợi ý.
    pub fn receive<S: DocumentStore + DirectoryReader>(&mut self, bench: &mut Session<S>, languages: &mut Languages) -> bool {
        if let Some(edits) = languages.take_import() {
            self.import(bench, &edits);
        }
        self.check(bench);
        let answer = languages.take_completions();
        let (Some(open), Some((items, incomplete))) = (&mut self.open, answer) else {
            return false;
        };
        let keep = open.shown.get(open.selected).filter(|_| open.moved).map(|&at| open.items[at].label.clone());
        open.asked = open.asking;
        open.waiting = false;
        open.incomplete = incomplete;
        open.from_server = items.len();
        open.items = items;
        open.shown.clear();
        let document = bench.editor().document();
        if let Some(path) = bench.editor().path() {
            open.add_local(languages.local_completions(document, path, open.cursor));
        }
        open.filter(document);
        if let Some(at) = keep.and_then(|label| open.shown.iter().position(|&at| open.items[at].label == label)) {
            open.selected = at;
        }
        if incomplete && open.asked != open.cursor {
            self.again(bench, languages);
        } else if open.manual && open.shown.is_empty() {
            self.close();
            return true;
        }
        false
    }

    /// Chèn mục đang chọn. `enter`: bấm Enter, khi đó mục không đổi gì thì trả `false` để Enter xuống dòng như thường.
    pub fn accept<S: DocumentStore + DirectoryReader>(
        &mut self,
        bench: &mut Session<S>,
        languages: &mut Languages,
        enter: bool,
    ) -> bool {
        self.check(bench);
        let Some(open) = self.open.take() else {
            return false;
        };
        let Some(item) = open.shown.get(open.selected).map(|&at| &open.items[at]) else {
            return false;
        };
        let document = bench.editor().document();
        let line = document.line(open.cursor.line);
        let (start, mut end) = open.range(item);
        end.col = end.col.min(line.chars().count());
        if enter && !item.imports && slice(line, start.col, end.col) == item.insert {
            return false;
        }
        let main = (start, end, item.insert.clone());
        let mut edits = plain(&item.extra);
        edits.push(main.clone());
        edits.sort_by_key(|(start, _, _)| *start);
        if item.imports && item.extra.is_empty() {
            let tab = open.tab;
            self.importing = Some(Importing { tab, line: start.line, above: above(document, start.line) });
            if let Some(path) = bench.editor().path() {
                languages.resolve_completion(path, item.id);
            }
        }
        let document = bench.text_mut();
        // Đứng ở cuối đoạn bị thay thì sau khi thay con trỏ nằm ngay sau chữ mới.
        document.goto(end);
        if !document.apply_edits(&edits) {
            document.apply_edits(&[main]);
        }
        true
    }

    /// Thêm dòng import cho mục vừa chèn, khi phần phía trên chỗ chèn vẫn như cũ.
    fn import<S: DocumentStore + DirectoryReader>(&mut self, bench: &mut Session<S>, edits: &[TextEdit]) {
        let Some(wanted) = self.importing.take() else {
            return;
        };
        let limit = Pos { line: wanted.line, col: 0 };
        if bench.tabs().active().id() != wanted.tab
            || edits.iter().any(|edit| edit.end > limit)
            || above(bench.editor().document(), wanted.line.min(bench.editor().document().line_count())) != wanted.above
        {
            return;
        }
        let fits = self.open.as_ref().is_some_and(|open| open.fits(bench));
        let before = bench.editor().document().cursor();
        if !bench.text_mut().apply_edits(&plain(edits)) || !fits {
            return;
        }
        // Đang gõ tên khác ở dưới: dòng import đẩy nó xuống, danh sách đi theo.
        let (revision, cursor) = (bench.editor().document().revision(), bench.editor().document().cursor());
        if let Some(open) = &mut self.open {
            let down = cursor.line - before.line;
            open.revision = revision;
            open.cursor = cursor;
            for pos in [&mut open.start, &mut open.asked, &mut open.asking] {
                pos.line += down;
            }
            for (start, end) in open.items.iter_mut().filter_map(|item| item.range.as_mut()) {
                start.line += down;
                end.line += down;
            }
        }
    }
}

/// Văn bản nhận được gợi ý: sửa được, đang hiện chữ, và chỉ có một con trỏ.
fn writable<S: DocumentStore + DirectoryReader>(bench: &Session<S>) -> bool {
    let document = bench.editor().document();
    !bench.is_blank()
        && !document.is_read_only()
        && document.extra_carets().is_empty()
        && bench.tabs().active().view() == ViewKind::Text
}

/// `:` và `>` chỉ tính khi là phần cuối của `::` và `->`.
fn completes_sign(line: &str, col: usize, last: char) -> bool {
    let before = col.checked_sub(2).and_then(|at| line.chars().nth(at));
    match last {
        ':' => before == Some(':'),
        '>' => before == Some('-'),
        _ => true,
    }
}
