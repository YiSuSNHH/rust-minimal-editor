//! Các file đang mở dạng tab. Mỗi tab giữ một `Editor`; ngôn ngữ tô màu suy từ tên file.
//! Luôn có ít nhất một tab. Đóng tab cuối thì thay bằng một buffer chưa có tên.
//! Mọi tab nằm chung một danh sách và ghi nó thuộc ô nào (ADR 0025), nên việc chạy trên mọi tab
//! (lưu, hỏi khi thoát, đọc lại file) không cần biết vùng soạn thảo đang chia thế nào.

use std::collections::HashMap;
use std::path::Path;

use crate::document::service::editor::Editor;
use crate::file_view::domain::{Lang, ViewKind, lang_for, views_for};
use crate::pane::domain::{Layout, PaneId, Side};

/// Danh tính của tab, không đổi khi tab được chuyển chỗ và không dùng lại sau khi đóng.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabId(u64);

/// Chỗ thả một tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabDrop {
    /// Vào cuối dãy tab của ô.
    Into(PaneId),
    /// Vào một ô mới ở cạnh của ô này.
    Beside(PaneId, Side),
}

#[derive(Debug)]
pub struct Tab {
    id: TabId,
    pane: PaneId,
    editor: Editor,
    view: ViewKind,
}

impl Tab {
    fn new(id: TabId, pane: PaneId, editor: Editor) -> Self {
        let view = if editor.is_picture() { ViewKind::Preview } else { ViewKind::Text };
        Self { id, pane, editor, view }
    }

    pub fn id(&self) -> TabId {
        self.id
    }

    pub fn pane(&self) -> PaneId {
        self.pane
    }

    /// Cách xem đang chọn của tab.
    pub fn view(&self) -> ViewKind {
        self.view
    }

    /// Đổi cách xem, chỉ khi file có cách xem đó. Trả `false` nếu không. Ảnh luôn ở `Preview`.
    pub fn set_view(&mut self, view: ViewKind) -> bool {
        if self.editor.is_picture() || !views_for(self.editor.path()).contains(&view) {
            return false;
        }
        self.view = view;
        true
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    pub fn lang(&self) -> Lang {
        lang_for(self.editor.path())
    }
}

/// Mỗi ô của `layout` luôn có ít nhất một tab, và `shown` ghi tab đang hiện của từng ô.
/// Ô đang chọn là ô chứa tab đang chọn.
#[derive(Debug)]
pub struct Tabs {
    items: Vec<Tab>,
    active: usize,
    layout: Layout,
    shown: HashMap<PaneId, TabId>,
    next: u64,
}

impl Tabs {
    pub fn new(editor: Editor) -> Self {
        let layout = Layout::default();
        let pane = layout.panes()[0];
        let tab = Tab::new(TabId(0), pane, editor);
        Self { shown: HashMap::from([(pane, tab.id)]), items: vec![tab], active: 0, layout, next: 1 }
    }

    fn tab(&mut self, pane: PaneId, editor: Editor) -> Tab {
        self.next += 1;
        Tab::new(TabId(self.next - 1), pane, editor)
    }

    /// Số tab của mọi ô.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active(&self) -> &Tab {
        &self.items[self.active]
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        &mut self.items[self.active]
    }

    /// Mọi tab, của mọi ô.
    pub fn iter(&self) -> impl Iterator<Item = &Tab> {
        self.items.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.items.iter_mut()
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn layout_mut(&mut self) -> &mut Layout {
        &mut self.layout
    }

    pub fn active_pane(&self) -> PaneId {
        self.active().pane
    }

    /// Tab của một ô theo thứ tự hiện, kèm chỉ số trong danh sách chung.
    pub fn in_pane(&self, pane: PaneId) -> impl Iterator<Item = (usize, &Tab)> {
        self.items.iter().enumerate().filter(move |(_, tab)| tab.pane == pane)
    }

    /// Chỉ số của tab đang hiện trong một ô.
    pub fn shown_in(&self, pane: PaneId) -> Option<usize> {
        self.position(*self.shown.get(&pane)?)
    }

    pub fn position(&self, id: TabId) -> Option<usize> {
        self.items.iter().position(|tab| tab.id == id)
    }

    pub fn get(&self, index: usize) -> Option<&Tab> {
        self.items.get(index)
    }

    /// Tab đang mở file này, nếu có, ở bất kỳ ô nào.
    pub fn find(&self, path: &Path) -> Option<usize> {
        self.items.iter().position(|tab| tab.editor.path() == Some(path))
    }

    /// Thêm tab mới ở cuối ô đang chọn và chọn nó.
    pub fn push(&mut self, editor: Editor) -> usize {
        let tab = self.tab(self.active_pane(), editor);
        self.items.push(tab);
        self.select(self.items.len() - 1)
    }

    fn select(&mut self, index: usize) -> usize {
        self.active = index;
        let tab = &self.items[index];
        self.shown.insert(tab.pane, tab.id);
        index
    }

    /// Chọn tab thứ `index`, và ô chứa nó. Trả `false` nếu không có tab đó.
    pub fn activate(&mut self, index: usize) -> bool {
        if index < self.items.len() {
            self.select(index);
            true
        } else {
            false
        }
    }

    /// Tab cách tab đang chọn `step` bước trong cùng ô, quay vòng.
    fn neighbour(&self, step: isize) -> usize {
        let own: Vec<usize> = self.in_pane(self.active_pane()).map(|(index, _)| index).collect();
        let at = own.iter().position(|index| *index == self.active).unwrap_or(0) as isize;
        own[(at + step).rem_euclid(own.len() as isize) as usize]
    }

    /// Tab kế bên phải trong cùng ô, quay vòng về đầu.
    pub fn next_index(&self) -> usize {
        self.neighbour(1)
    }

    /// Tab kế bên trái trong cùng ô, quay vòng về cuối.
    pub fn prev_index(&self) -> usize {
        self.neighbour(-1)
    }

    /// Lấy tab đang chọn ra. Tab bên phải trong cùng ô thành tab chọn, không có thì lấy tab bên trái.
    /// Ô hết tab thì bị bỏ, và ô bên cạnh được chọn. Không dùng khi chỉ còn một tab.
    fn take_active(&mut self) -> Tab {
        let tab = self.items.remove(self.active);
        let own: Vec<usize> = self.in_pane(tab.pane).map(|(index, _)| index).collect();
        let next = own.iter().find(|index| **index >= self.active).or(own.last()).copied();
        let next = next.or_else(|| {
            self.shown.remove(&tab.pane);
            let near = self.layout.remove(tab.pane)?;
            self.shown_in(near)
        });
        self.select(next.unwrap_or(0));
        tab
    }

    /// Bỏ tab đang chọn. Bỏ tab cuối cùng thì để lại một buffer trống.
    pub fn remove_active(&mut self) {
        if self.items.len() == 1 {
            self.replace_active(Editor::untitled());
        } else {
            self.take_active();
        }
    }

    /// Thay tab đang chọn bằng `editor`. Dùng khi chỗ trống nhường chỗ cho file mở đầu tiên.
    pub fn replace_active(&mut self, editor: Editor) {
        self.items[self.active] = self.tab(self.active_pane(), editor);
        self.select(self.active);
    }

    /// Thả tab ở `to` có đổi gì không. Ô chỉ có đúng tab đó thì chia ra vẫn như cũ.
    pub fn can_move(&self, id: TabId, to: TabDrop) -> bool {
        let Some(tab) = self.items.iter().find(|tab| tab.id == id) else {
            return false;
        };
        let (TabDrop::Into(pane) | TabDrop::Beside(pane, _)) = to;
        self.shown.contains_key(&pane)
            && (pane != tab.pane || (matches!(to, TabDrop::Beside(..)) && self.in_pane(pane).count() > 1))
    }

    /// Chuyển tab sang chỗ khác cùng nội dung, con trỏ và lịch sử hoàn tác, rồi chọn nó.
    /// Trả `false` và không đổi gì khi `can_move` là `false`.
    pub fn move_tab(&mut self, id: TabId, to: TabDrop) -> bool {
        if !self.can_move(id, to) {
            return false;
        }
        let pane = match to {
            TabDrop::Into(pane) => Some(pane),
            TabDrop::Beside(pane, side) => self.layout.split(pane, side),
        };
        let (Some(pane), Some(index)) = (pane, self.position(id)) else {
            return false;
        };
        // Ô cũ vẫn hiện tab nó đang hiện, trừ khi đó chính là tab bị chuyển.
        let old = self.items[index].pane;
        let kept = self.shown[&old];
        self.active = index;
        let mut tab = self.take_active();
        if kept != id {
            self.shown.insert(old, kept);
        }
        tab.pane = pane;
        self.items.push(tab);
        self.select(self.items.len() - 1);
        true
    }

    /// Tab đầu tiên còn thay đổi chưa lưu, ở bất kỳ ô nào.
    pub fn first_modified(&self) -> Option<usize> {
        self.items.iter().position(|tab| tab.editor.document().is_modified())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(path: &str) -> Editor {
        let store = Empty;
        Editor::open(&store, Path::new(path)).unwrap()
    }

    /// Đĩa rỗng: mọi file là chưa tồn tại, nên mở ra là buffer trống gắn tên.
    struct Empty;

    impl crate::engine::DocumentStore for Empty {
        fn stamp(&self, _: &Path) -> Result<Option<crate::engine::Stamp>, crate::engine::StoreError> {
            Ok(None)
        }
        fn read(&self, _: &Path) -> Result<Vec<u8>, crate::engine::StoreError> {
            unreachable!("file không tồn tại thì không đọc")
        }
        fn write(&self, _: &Path, _: &[u8]) -> Result<crate::engine::Stamp, crate::engine::StoreError> {
            unreachable!("test không ghi")
        }
    }

    #[test]
    fn push_activates_the_new_tab_and_find_returns_it() {
        let mut tabs = Tabs::new(Editor::untitled());
        let index = tabs.push(named("/p/a.md"));
        assert_eq!(index, 1);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(tabs.find(Path::new("/p/a.md")), Some(1));
        assert_eq!(tabs.find(Path::new("/p/b.md")), None);
    }

    #[test]
    fn next_and_prev_wrap_around() {
        let mut tabs = Tabs::new(named("/p/a.md"));
        tabs.push(named("/p/b.md"));
        assert_eq!(tabs.next_index(), 0);
        assert!(tabs.activate(0));
        assert_eq!(tabs.prev_index(), 1);
        assert!(!tabs.activate(5));
        assert_eq!(tabs.active_index(), 0);
    }

    #[test]
    fn removing_the_active_tab_picks_the_neighbour_on_the_right_then_the_left() {
        let mut tabs = Tabs::new(named("/p/a.md"));
        tabs.push(named("/p/b.md"));
        tabs.push(named("/p/c.md"));
        tabs.activate(1);
        tabs.remove_active();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active().editor().path(), Some(Path::new("/p/c.md")));
        tabs.remove_active();
        assert_eq!(tabs.active().editor().path(), Some(Path::new("/p/a.md")));
    }

    #[test]
    fn removing_the_last_tab_leaves_an_untitled_buffer() {
        let mut tabs = Tabs::new(named("/p/a.md"));
        tabs.remove_active();
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs.active().editor().path(), None);
    }

    #[test]
    fn language_follows_each_tabs_own_file_name() {
        let mut tabs = Tabs::new(named("/p/a.rs"));
        tabs.push(named("/p/notes.txt"));
        assert_eq!(tabs.active().lang(), lang_for(Some(Path::new("/p/notes.txt"))));
        tabs.activate(0);
        assert_eq!(tabs.active().lang(), lang_for(Some(Path::new("/p/a.rs"))));
    }

    /// Đường dẫn của các tab trong từng ô, theo thứ tự ô.
    fn by_pane(tabs: &Tabs) -> Vec<Vec<String>> {
        let name = |tab: &Tab| tab.editor().path().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        tabs.layout().panes().into_iter().map(|pane| tabs.in_pane(pane).map(|(_, tab)| name(tab)).collect()).collect()
    }

    fn three() -> Tabs {
        let mut tabs = Tabs::new(named("a"));
        tabs.push(named("b"));
        tabs.push(named("c"));
        tabs
    }

    #[test]
    fn a_tab_moves_beside_with_its_text_and_undo_history() {
        let mut tabs = three();
        tabs.active_mut().editor_mut().document_mut().insert_char('x');
        let (id, pane) = (tabs.active().id(), tabs.active_pane());
        assert!(tabs.move_tab(id, TabDrop::Beside(pane, Side::Right)));
        assert_eq!(by_pane(&tabs), [vec!["a", "b"], vec!["c"]]);
        assert_eq!(tabs.active().id(), id);
        assert_ne!(tabs.active_pane(), pane);
        assert_eq!(tabs.get(tabs.shown_in(pane).unwrap()).unwrap().editor().path(), Some(Path::new("b")));
        let document = tabs.active_mut().editor_mut().document_mut();
        assert_eq!(document.to_text(), "x");
        assert!(document.undo());
        assert_eq!(document.to_text(), "");
    }

    #[test]
    fn moving_a_hidden_tab_leaves_the_shown_one_in_place() {
        let mut tabs = three();
        let (a, c, pane) = (tabs.get(0).unwrap().id(), tabs.active().id(), tabs.active_pane());
        assert!(tabs.move_tab(a, TabDrop::Beside(pane, Side::Left)));
        assert_eq!(by_pane(&tabs), [vec!["a"], vec!["b", "c"]]);
        assert_eq!(tabs.shown_in(pane), tabs.position(c));
    }

    #[test]
    fn a_pane_that_loses_its_last_tab_is_dropped() {
        let mut tabs = three();
        let (id, pane) = (tabs.active().id(), tabs.active_pane());
        tabs.move_tab(id, TabDrop::Beside(pane, Side::Bottom));
        assert!(tabs.move_tab(id, TabDrop::Into(pane)), "kéo về ô cũ");
        assert_eq!(by_pane(&tabs), [["a", "b", "c"]]);
        tabs.move_tab(id, TabDrop::Beside(pane, Side::Bottom));
        tabs.remove_active();
        assert_eq!(by_pane(&tabs), [["a", "b"]]);
        assert_eq!(tabs.active().editor().path(), Some(Path::new("b")), "về tab mà ô kia đang hiện");
    }

    #[test]
    fn next_prev_and_close_stay_inside_the_pane() {
        let mut tabs = three();
        let (b, pane) = (tabs.get(1).unwrap().id(), tabs.active_pane());
        tabs.move_tab(b, TabDrop::Beside(pane, Side::Right));
        assert_eq!(tabs.next_index(), tabs.active_index(), "ô chỉ có một tab");
        tabs.activate(0);
        assert_eq!(tabs.get(tabs.next_index()).unwrap().editor().path(), Some(Path::new("c")));
        assert_eq!(tabs.get(tabs.prev_index()).unwrap().editor().path(), Some(Path::new("c")));
        tabs.remove_active();
        assert_eq!(by_pane(&tabs), [["c"], ["b"]]);
        assert_eq!(tabs.active().editor().path(), Some(Path::new("c")));
        tabs.push(named("d"));
        assert_eq!(by_pane(&tabs), [vec!["c", "d"], vec!["b"]], "file mới vào ô đang chọn");
    }

    #[test]
    fn drops_that_change_nothing_are_refused() {
        let mut tabs = Tabs::new(named("a"));
        let (id, pane) = (tabs.active().id(), tabs.active_pane());
        assert!(!tabs.move_tab(id, TabDrop::Into(pane)));
        assert!(!tabs.move_tab(id, TabDrop::Beside(pane, Side::Left)), "ô chỉ có đúng tab này");
        assert_eq!(tabs.layout().panes(), [pane]);
        tabs.push(named("b"));
        let gone = tabs.active().id();
        tabs.remove_active();
        assert!(!tabs.move_tab(gone, TabDrop::Into(pane)), "tab đã đóng trong lúc kéo");
    }

    /// Chuyển và đóng ngẫu nhiên: mỗi ô luôn có tab, và tab đang hiện luôn thuộc ô đó.
    #[test]
    fn random_moves_keep_every_pane_filled() {
        let mut tabs = Tabs::new(named("0"));
        let mut seed: usize = 7;
        let mut pick = |limit: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            (seed >> 8) % limit
        };
        for step in 1..3000 {
            let panes = tabs.layout().panes();
            let pane = panes[pick(panes.len())];
            let id = tabs.get(pick(tabs.len())).unwrap().id();
            match pick(5) {
                0 | 1 if tabs.len() < 12 => {
                    tabs.push(named(&step.to_string()));
                }
                2 => tabs.remove_active(),
                3 => {
                    tabs.move_tab(id, TabDrop::Into(pane));
                }
                _ => {
                    let side = [Side::Left, Side::Right, Side::Top, Side::Bottom][pick(4)];
                    tabs.move_tab(id, TabDrop::Beside(pane, side));
                }
            }
            let panes = tabs.layout().panes();
            for pane in &panes {
                let shown = tabs.shown_in(*pane).and_then(|index| tabs.get(index)).expect("ô có tab hiện");
                assert_eq!(shown.pane(), *pane);
            }
            assert_eq!(panes.iter().map(|pane| tabs.in_pane(*pane).count()).sum::<usize>(), tabs.len());
            assert_eq!(tabs.shown_in(tabs.active_pane()), Some(tabs.active_index()));
            assert_eq!(tabs.shown.len(), panes.len());
        }
    }
}
