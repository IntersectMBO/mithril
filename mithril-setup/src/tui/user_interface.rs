//! User interface of the setups in the terminal

use async_trait::async_trait;

use crate::runner::{ReviewOutcome, SetupResult, UserInterface};
use crate::schema::{FieldError, FieldSpec};
use crate::store::Store;
use crate::tui::terminal;

/// User interface of a setup in the terminal: the review table, then the result screen
pub struct TuiUserInterface {
    specs: Vec<FieldSpec>,
    setup_result: SetupResult,
}

impl TuiUserInterface {
    /// Create the interface reviewing the values described by the specs, then showing the result
    /// of the setup
    pub fn new(specs: Vec<FieldSpec>, setup_result: SetupResult) -> Self {
        Self {
            specs,
            setup_result,
        }
    }
}

#[async_trait]
impl UserInterface for TuiUserInterface {
    async fn review(&self, store: Store, errors: Vec<FieldError>) -> Result<ReviewOutcome, String> {
        let specs = self.specs.clone();

        tokio::task::spawn_blocking(move || terminal::review(specs, store, errors))
            .await
            .map_err(|error| format!("Review task failed: {error}"))?
            .map_err(|error| format!("Review failed: {error}"))
    }

    async fn show_result(&self) -> Result<(), String> {
        let setup_result = self.setup_result.clone();

        tokio::task::spawn_blocking(move || terminal::show_result(setup_result))
            .await
            .map_err(|error| format!("Result task failed: {error}"))?
            .map_err(|error| format!("Result display failed: {error}"))
    }
}
