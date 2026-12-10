//! Generation building blocks of the setup artifacts
//!
//! They are independent of any setup, so every setup reuses them to render its artifacts.

mod error;
mod shell;
mod template;

pub use error::*;
pub use shell::*;
pub use template::*;
