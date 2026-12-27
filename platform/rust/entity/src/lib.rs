//! Luật cắm module: extension khai báo loại, entity, ổ và quan hệ cắm. Không I/O, không thư viện ngoài.
//! `Registry` là aggregate root; mọi thay đổi đều kiểm tra trước khi áp dụng.

pub mod domain;

pub use domain::attribute::{Attribute, AttributeRole, AttributeSet};
pub use domain::entity::{Entity, EntityId};
pub use domain::error::EntityError;
pub use domain::extended_type::{ExtendedType, STANDARDS, Slot, SlotMode, is_standard};
pub use domain::extension::Extension;
pub use domain::layout::LayoutEntry;
pub use domain::registry::{Registry, RegistryEvent};
pub use domain::relation::Relation;
pub use domain::value::{ChoiceOption, Value, ValueType, Values};
