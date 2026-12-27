//! Khung cắm module: kiểu chung, và (ở các lát sau) trait Module, hàng đợi yêu cầu, bố cục.

// Tạm cho phép dead code: các kiểu này sẽ được dùng khi có trait Module ở lát sau. Xóa dòng này khi đó.
#![allow(dead_code)]

pub mod catalog;
pub mod domain;
pub mod engine;
pub mod handler;
pub mod layout;
pub mod service;
pub mod status;
pub mod view;
