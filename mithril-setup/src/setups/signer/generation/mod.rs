//! Generation of the setup script of the Mithril signer

mod setup_script;

pub use setup_script::{SIGNER_SETUP_SCRIPT_NAME, signer_setup_script};

#[cfg(all(test, unix))]
mod tests;
