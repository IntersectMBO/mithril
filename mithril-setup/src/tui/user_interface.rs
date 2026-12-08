//! User interface of the setups in the terminal

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;

use crate::runner::{ReviewOutcome, SetupResult, UserInterface};
use crate::schema::{FieldError, FieldSpec};
use crate::store::Store;
use crate::tui::review::model::ReviewModel;
use crate::tui::terminal::{self, TerminalSession};

/// User interface of a setup in the terminal: the review table, then the result screen
pub struct TuiUserInterface {
    specs: Vec<FieldSpec>,
    guess_keys: Vec<&'static str>,
    setup_result: SetupResult,
    /// Row selected when the last review ended, so that the next review starts on it
    last_selected: Mutex<usize>,
    /// Terminal kept between the reviews, so that a review following another one does not blink
    session: Mutex<Option<TerminalSession>>,
    /// Message told to the user, shown in a popup when the next review starts
    pending_notice: Mutex<Option<String>>,
}

impl TuiUserInterface {
    /// Create the interface reviewing the values described by the specs, then showing the result
    /// of the setup
    pub fn new(specs: Vec<FieldSpec>, setup_result: SetupResult) -> Self {
        Self {
            specs,
            guess_keys: vec![],
            setup_result,
            last_selected: Mutex::new(0),
            session: Mutex::new(None),
            pending_notice: Mutex::new(None),
        }
    }

    /// Interrupt the review when the value of one of the given keys is changed, so that the
    /// values guessed from it are guessed again
    pub fn with_guess_keys(mut self, guess_keys: &[&'static str]) -> Self {
        self.guess_keys = guess_keys.to_vec();
        self
    }
}

/// Lock the given mutex, recovering it when poisoned
///
/// The locked values are only replaced or taken whole, so a panic of a previous holder can't leave
/// them half-updated.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[async_trait]
impl UserInterface for TuiUserInterface {
    async fn notify(&self, message: String) -> Result<(), String> {
        // Shown over the next review, so that the user reads it next to the values to fill
        *lock(&self.pending_notice) = Some(message);
        Ok(())
    }

    async fn review(&self, store: Store, errors: Vec<FieldError>) -> Result<ReviewOutcome, String> {
        let last_selected = *lock(&self.last_selected);
        let mut model = ReviewModel::new(self.specs.clone(), store, errors)
            .with_guess_keys(&self.guess_keys)
            .with_selected(last_selected);
        if let Some(message) = lock(&self.pending_notice).take() {
            model = model.with_notice(&message);
        }

        let session = lock(&self.session).take();

        // On a failure the session is dropped, which restores the terminal
        let (session, outcome, selected) = tokio::task::spawn_blocking(move || {
            let mut session = match session {
                Some(session) => session,
                None => TerminalSession::enter()?,
            };
            let (outcome, selected) = terminal::review(&mut session, model)?;

            Ok::<_, std::io::Error>((session, outcome, selected))
        })
        .await
        .map_err(|error| format!("Review task failed: {error}"))?
        .map_err(|error| format!("Review failed: {error}"))?;
        *lock(&self.session) = Some(session);
        *lock(&self.last_selected) = selected;

        Ok(outcome)
    }

    async fn show_result(&self) -> Result<(), String> {
        // Leave the review terminal: the result screen does not capture the mouse, so that the
        // command can be selected
        drop(lock(&self.session).take());
        let setup_result = self.setup_result.clone();

        tokio::task::spawn_blocking(move || terminal::show_result(setup_result))
            .await
            .map_err(|error| format!("Result task failed: {error}"))?
            .map_err(|error| format!("Result display failed: {error}"))
    }
}
