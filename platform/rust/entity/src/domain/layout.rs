//! Một mục trong file layout, đã đọc thành dữ liệu. Đọc JSON là việc của app.

use crate::domain::value::{Value, Values};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutEntry {
    pub module: String,
    /// `Some(false)` là tắt, `Some(true)` là bật lại. `None` là giữ nguyên.
    pub enabled: Option<bool>,
    /// `(module chứa, tên ổ)`, từ chuỗi `"module.ổ"`.
    pub place: Option<(String, String)>,
    /// Dimension và metric của quan hệ.
    pub relation: Values,
    /// Giá trị riêng của module.
    pub set: Values,
}

impl LayoutEntry {
    pub fn new(module: &str) -> Self {
        Self { module: module.into(), ..Self::default() }
    }

    pub fn place(mut self, target: &str, slot: &str) -> Self {
        self.place = Some((target.into(), slot.into()));
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = Some(on);
        self
    }

    pub fn relation(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.relation.insert(key.into(), value.into());
        self
    }

    pub fn set(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.set.insert(key.into(), value.into());
        self
    }

    /// Đọc chuỗi `"module.ổ"`. Thiếu dấu chấm, hoặc một trong hai phần rỗng, là sai.
    pub fn parse_plug(plug: &str) -> Option<(String, String)> {
        let (module, slot) = plug.split_once('.')?;
        (!module.is_empty() && !slot.is_empty()).then(|| (module.into(), slot.into()))
    }
}
