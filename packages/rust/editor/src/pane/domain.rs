//! Bố cục các ô: một cây nhị phân, mỗi lá là một ô (ADR 0025). Chỉ biết ô nào nằm đâu, không biết tab.

/// Phần nhỏ nhất mà một bên của đường chia được giữ.
const MIN_RATIO: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PaneId(u32);

/// Cạnh của một ô, nơi ô mới xuất hiện khi chia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// Hai phần nằm cạnh nhau (`Row`) hay chồng lên nhau (`Column`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
}

/// Hình chữ nhật, đơn vị do bên gọi chọn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Khe giữa hai phần. `split` là số thứ tự để gọi `Layout::set_ratio`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divider {
    pub split: usize,
    pub axis: Axis,
    pub gap: Area,
    /// Cả vùng được chia, để đổi vị trí chuột thành tỉ lệ.
    pub whole: Area,
}

#[derive(Debug)]
enum Node {
    Leaf(PaneId),
    Split { axis: Axis, ratio: f32, first: Box<Node>, second: Box<Node> },
}

#[derive(Debug)]
pub struct Layout {
    root: Node,
    next: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Self { root: Node::Leaf(PaneId(0)), next: 1 }
    }
}

impl Layout {
    /// Các ô, từ trái sang phải và từ trên xuống dưới. Luôn có ít nhất một ô.
    pub fn panes(&self) -> Vec<PaneId> {
        let mut found = Vec::new();
        self.root.collect(&mut found);
        found
    }

    /// Chia đôi `target`. Ô mới nằm ở `side`. Trả `None` nếu không có ô đó.
    pub fn split(&mut self, target: PaneId, side: Side) -> Option<PaneId> {
        let leaf = self.root.leaf_mut(target)?;
        let new = PaneId(self.next);
        self.next += 1;
        let (old, added) = (Box::new(Node::Leaf(target)), Box::new(Node::Leaf(new)));
        let axis = if matches!(side, Side::Left | Side::Right) { Axis::Row } else { Axis::Column };
        let (first, second) = if matches!(side, Side::Left | Side::Top) { (added, old) } else { (old, added) };
        *leaf = Node::Split { axis, ratio: 0.5, first, second };
        Some(new)
    }

    /// Bỏ một ô; phần bên cạnh chiếm chỗ của nó. Trả ô gần nhất trong phần đó.
    /// Ô duy nhất thì không bỏ được.
    pub fn remove(&mut self, pane: PaneId) -> Option<PaneId> {
        self.root.remove(pane)
    }

    /// Đổi tỉ lệ của đường chia thứ `split`, giữ cho cả hai bên còn thấy được.
    pub fn set_ratio(&mut self, split: usize, value: f32) {
        if value.is_finite()
            && let Some(ratio) = self.root.ratio_mut(&mut { split })
        {
            *ratio = value.clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        }
    }

    /// Chỗ của từng ô và từng khe trong `area`. `gap` là bề rộng của khe.
    pub fn place(&self, area: Area, gap: f32) -> (Vec<(PaneId, Area)>, Vec<Divider>) {
        let (mut panes, mut dividers) = (Vec::new(), Vec::new());
        self.root.place(area, gap, &mut panes, &mut dividers);
        (panes, dividers)
    }
}

impl Node {
    fn collect(&self, found: &mut Vec<PaneId>) {
        match self {
            Self::Leaf(pane) => found.push(*pane),
            Self::Split { first, second, .. } => {
                first.collect(found);
                second.collect(found);
            }
        }
    }

    fn leaf_mut(&mut self, target: PaneId) -> Option<&mut Self> {
        match self {
            Self::Leaf(pane) if *pane == target => Some(self),
            Self::Leaf(_) => None,
            Self::Split { first, second, .. } => first.leaf_mut(target).or_else(|| second.leaf_mut(target)),
        }
    }

    fn remove(&mut self, pane: PaneId) -> Option<PaneId> {
        let Self::Split { first, second, .. } = self else {
            return None;
        };
        let is_pane = |node: &Self| matches!(node, Self::Leaf(found) if *found == pane);
        // `near` là ô sát chỗ vừa bỏ: đầu phần sau, hoặc cuối phần trước.
        let (kept, from_start) = if is_pane(first) {
            (second, true)
        } else if is_pane(second) {
            (first, false)
        } else {
            return first.remove(pane).or_else(|| second.remove(pane));
        };
        let mut leaves = Vec::new();
        kept.collect(&mut leaves);
        let near = if from_start { leaves.first() } else { leaves.last() }.copied();
        let kept = std::mem::replace(&mut **kept, Self::Leaf(pane));
        *self = kept;
        near
    }

    /// Đường chia thứ `left`, đếm từ gốc xuống, phần đầu trước. Cùng thứ tự với `place`.
    fn ratio_mut(&mut self, left: &mut usize) -> Option<&mut f32> {
        let Self::Split { ratio, first, second, .. } = self else {
            return None;
        };
        if *left == 0 {
            return Some(ratio);
        }
        *left -= 1;
        match first.ratio_mut(left) {
            Some(found) => Some(found),
            None => second.ratio_mut(left),
        }
    }

    fn place(&self, area: Area, gap: f32, panes: &mut Vec<(PaneId, Area)>, dividers: &mut Vec<Divider>) {
        match self {
            Self::Leaf(pane) => panes.push((*pane, area)),
            Self::Split { axis, ratio, first, second } => {
                let total = if *axis == Axis::Row { area.width } else { area.height };
                let room = (total - gap).max(0.0);
                // Làm tròn để chữ và đường kẻ không bị nhòe.
                let before = (room * ratio).round();
                let cut = |start: f32, length: f32| match axis {
                    Axis::Row => Area { x: area.x + start, width: length, ..area },
                    Axis::Column => Area { y: area.y + start, height: length, ..area },
                };
                dividers.push(Divider { split: dividers.len(), axis: *axis, gap: cut(before, gap), whole: area });
                first.place(cut(0.0, before), gap, panes, dividers);
                second.place(cut(before + gap, room - before), gap, panes, dividers);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area { x: 0.0, y: 0.0, width: 104.0, height: 54.0 };

    #[test]
    fn each_side_puts_the_new_pane_where_it_was_asked() {
        for (side, new_first, axis) in [
            (Side::Left, true, Axis::Row),
            (Side::Right, false, Axis::Row),
            (Side::Top, true, Axis::Column),
            (Side::Bottom, false, Axis::Column),
        ] {
            let mut layout = Layout::default();
            let old = layout.panes()[0];
            let new = layout.split(old, side).unwrap();
            assert_eq!(layout.panes(), if new_first { [new, old] } else { [old, new] }, "{side:?}");
            assert_eq!(layout.place(AREA, 4.0).1[0].axis, axis);
        }
    }

    #[test]
    fn two_more_splits_make_four_equal_quarters() {
        let mut layout = Layout::default();
        let left = layout.panes()[0];
        let right = layout.split(left, Side::Right).unwrap();
        layout.split(left, Side::Bottom).unwrap();
        layout.split(right, Side::Bottom).unwrap();
        let (panes, dividers) = layout.place(AREA, 4.0);
        let corners: Vec<(f32, f32)> = panes.iter().map(|(_, area)| (area.x, area.y)).collect();
        assert_eq!(corners, [(0.0, 0.0), (0.0, 29.0), (54.0, 0.0), (54.0, 29.0)]);
        assert!(panes.iter().all(|(_, area)| (area.width, area.height) == (50.0, 25.0)));
        assert_eq!(dividers.len(), 3);
    }

    #[test]
    fn removing_a_pane_gives_its_room_to_the_neighbour() {
        let mut layout = Layout::default();
        let left = layout.panes()[0];
        let right = layout.split(left, Side::Right).unwrap();
        let below = layout.split(right, Side::Bottom).unwrap();
        assert_eq!(layout.remove(left), Some(right), "ô sát chỗ vừa bỏ");
        assert_eq!(layout.panes(), [right, below]);
        assert_eq!(layout.remove(below), Some(right));
        assert_eq!(layout.place(AREA, 4.0).0, [(right, AREA)]);
        assert_eq!(layout.remove(right), None, "ô cuối cùng ở lại");
        assert_eq!(layout.panes(), [right]);
    }

    #[test]
    fn a_ratio_changes_only_its_own_divider_and_stays_visible() {
        let mut layout = Layout::default();
        let left = layout.panes()[0];
        let right = layout.split(left, Side::Right).unwrap();
        layout.split(left, Side::Bottom).unwrap();
        layout.split(right, Side::Bottom).unwrap();
        // Thứ tự: đường dọc ở giữa, đường ngang bên trái, đường ngang bên phải.
        for index in 0..3 {
            let before = layout.place(AREA, 4.0).1;
            layout.set_ratio(index, 0.8);
            let after = layout.place(AREA, 4.0).1;
            assert_ne!(before[index].gap, after[index].gap);
            assert_eq!(after[index].split, index);
        }
        layout.set_ratio(0, 5.0);
        assert_eq!(layout.place(AREA, 4.0).0[0].1.width, 90.0);
        layout.set_ratio(0, f32::NAN);
        layout.set_ratio(99, 0.5);
        assert_eq!(layout.place(AREA, 4.0).0[0].1.width, 90.0);
    }
}
