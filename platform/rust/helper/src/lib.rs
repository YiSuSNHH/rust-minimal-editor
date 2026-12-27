//! Small business-independent helpers shared by the core crates and applications.

pub mod env;
pub mod lenient;

pub use env::{Env, EnvError};
