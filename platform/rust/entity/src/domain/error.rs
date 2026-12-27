use std::fmt;

use crate::domain::entity::EntityId;

/// Lý do một thay đổi bị từ chối. Khi có lỗi, `Registry` giữ nguyên như trước.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntityError {
    /// Khóa trống hoặc có ký tự ngoài `a-z 0-9 . _ -`.
    BadKey { key: String },
    /// Khóa hoặc thực thể đã có.
    Duplicate { key: String },
    UnknownType { key: String },
    UnknownStandard { name: String },
    UnknownEntity { id: EntityId },
    UnknownAttribute { key: String },
    UnknownSlot { target: EntityId, slot: String },
    /// Giá trị không đúng kiểu, hoặc metric không phải số.
    BadValue { key: String },
    /// Loại của thực thể không vừa chuẩn mà ổ nhận.
    NotFit { slot: String, accepts: String, id: EntityId },
    /// Cắm như vậy sẽ thành vòng tròn.
    Cycle { id: EntityId },
    /// Layout nhắc tới module không có trong app.
    UnknownModule { name: String },
    /// Module bắt buộc không được tắt hoặc thiếu chỗ cắm.
    Required { name: String },
    /// Tắt một thứ đang chứa module bắt buộc.
    HasRequired { name: String, inner: String },
    /// Bật lại hoặc gán giá trị cho quan hệ mà module chưa có chỗ cắm.
    NotPlaced { name: String },
    /// Layout đặt giá trị mà attribute không cho phép đặt ở đó.
    NotInLayout { key: String },
}

impl fmt::Display for EntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadKey { key } => write!(f, "khóa không hợp lệ: \"{key}\""),
            Self::Duplicate { key } => write!(f, "\"{key}\" đã có"),
            Self::UnknownType { key } => write!(f, "không có loại \"{key}\""),
            Self::UnknownStandard { name } => write!(f, "không có chuẩn \"{name}\""),
            Self::UnknownEntity { id } => write!(f, "không có thực thể \"{id}\""),
            Self::UnknownAttribute { key } => write!(f, "không có attribute \"{key}\""),
            Self::UnknownSlot { target, slot } => write!(f, "\"{target}\" không có ổ \"{slot}\""),
            Self::BadValue { key } => write!(f, "giá trị không hợp lệ cho \"{key}\""),
            Self::NotFit { slot, accepts, id } => {
                write!(f, "ổ \"{slot}\" chỉ nhận chuẩn \"{accepts}\", \"{id}\" không vừa")
            }
            Self::Cycle { id } => write!(f, "\"{id}\" không thể cắm vào chính nó hoặc phần bên trong nó"),
            Self::UnknownModule { name } => write!(f, "không có module \"{name}\""),
            Self::Required { name } => write!(f, "\"{name}\" là module bắt buộc, không tắt được"),
            Self::HasRequired { name, inner } => {
                write!(f, "\"{name}\" đang chứa \"{inner}\" là module bắt buộc, không tắt được")
            }
            Self::NotPlaced { name } => write!(f, "\"{name}\" chưa có chỗ cắm"),
            Self::NotInLayout { key } => write!(f, "\"{key}\" phải đặt trong settings, không đặt trong layout"),
        }
    }
}

impl std::error::Error for EntityError {}
