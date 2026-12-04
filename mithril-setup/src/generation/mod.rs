//! Generation of the setup artifacts: the files an operator runs to install and start the nodes
//!
//! The generation is pure: it takes the setup parameters and returns the content of the files,
//! writing them is left to the setups.

mod environment_file;
mod script_template;
mod setup_artifacts;
pub mod signer;

pub use environment_file::*;
pub use script_template::*;
pub use setup_artifacts::*;
