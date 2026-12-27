//! Terminal ngoài.

pub mod engine;
mod service;

pub use service::{NAME, Terminal};
#[cfg(test)]
pub use service::Opener;
