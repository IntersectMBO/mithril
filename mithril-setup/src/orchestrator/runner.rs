//! Runner of the orchestrator: executes the effects requested by the state machine (imperative shell)

use async_trait::async_trait;

use crate::schema::FieldError;
use crate::state_machine::{Effect, Event, State, transition};
use crate::store::Store;

/// Outcome of the user review
#[derive(Debug, Clone, PartialEq)]
pub enum ReviewOutcome {
    /// The user confirmed the reviewed store
    Confirmed(Store),

    /// The user changed a value that other values are guessed from, the review is interrupted
    /// so that they are guessed again
    Edited(Store),

    /// The user aborted the flow
    Aborted,
}

/// Result of the setup shown to the user once the values are saved
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupResult {
    /// What the setup produced
    pub message: &'static str,

    /// Command the user runs to finish the setup
    pub command: &'static str,
}

/// Outcome of a run that did not fail
#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    /// The flow completed
    Completed,

    /// The user aborted the flow
    Aborted,
}

/// Performs the setup work requested by the state machine effects
#[async_trait]
pub trait EffectHandler: Send + Sync {
    /// Discover the fields's values from the environment
    async fn discover(&self) -> Result<Store, String>;

    /// Guess the fields's values from the discovered ones
    async fn guess(&self, store: Store) -> Result<Store, String>;

    /// Check the integrity of the store
    async fn validate(&self, store: Store) -> Result<(), Vec<FieldError>>;

    /// Save the store to the desired output
    async fn export_to_artifact(&self, store: Store) -> Result<(), String>;
}

/// Performs the user interactions requested by the state machine effects
#[async_trait]
pub trait UserInterface: Send + Sync {
    /// Let the user review the store, telling them the notice first if any (ie: why the discovery
    /// failed), returns the confirmed store or the user abort, or the reason of the review failure
    async fn review(
        &self,
        store: Store,
        errors: Vec<FieldError>,
        notice: Option<String>,
    ) -> Result<ReviewOutcome, String>;

    /// Show the result of the setup until the user closes it, or the reason of the result display
    /// failure
    async fn show_result(&self) -> Result<(), String>;
}

/// Run the state machine until a final state, executing the effects with the given handler and
/// user interface
pub async fn run(
    handler: &dyn EffectHandler,
    user_interface: &dyn UserInterface,
) -> Result<RunOutcome, String> {
    let (mut state, mut effect) = transition(&State::Idle, Event::Started)?;

    while let Some(current_effect) = effect {
        let event = execute(handler, user_interface, current_effect).await;
        (state, effect) = transition(&state, event)?;
    }

    match state {
        State::Done => Ok(RunOutcome::Completed),
        State::Aborted => Ok(RunOutcome::Aborted),
        State::Failed(reason) => Err(reason),
        state => Err(format!(
            "Orchestrator stopped in a non final state: {state:?}"
        )),
    }
}

async fn execute(
    handler: &dyn EffectHandler,
    user_interface: &dyn UserInterface,
    effect: Effect,
) -> Event {
    match effect {
        Effect::Discover => Event::Discovered(handler.discover().await),
        Effect::Guess(store) => Event::Guessed(handler.guess(store).await),
        Effect::Review {
            store,
            errors,
            notice,
        } => match user_interface.review(store, errors, notice).await {
            Ok(ReviewOutcome::Confirmed(store)) => Event::Reviewed(Ok(store)),
            Ok(ReviewOutcome::Edited(store)) => Event::Edited(store),
            Ok(ReviewOutcome::Aborted) => Event::Aborted,
            Err(reason) => Event::Reviewed(Err(reason)),
        },
        Effect::Validate(store) => Event::Validated(handler.validate(store).await),
        Effect::Save(store) => Event::Saved(handler.export_to_artifact(store).await),
        Effect::ShowResult => Event::ResultShown(user_interface.show_result().await),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use crate::store::Origin;

    use super::*;

    struct FakeHandler {
        discover_result: Result<Store, String>,
        validate_results: Mutex<VecDeque<Result<(), Vec<FieldError>>>>,
        export_result: Result<(), String>,
    }

    impl FakeHandler {
        fn succeeding() -> Self {
            Self {
                discover_result: Ok(Store::default()),
                validate_results: Mutex::new(VecDeque::new()),
                export_result: Ok(()),
            }
        }
    }

    #[async_trait]
    impl EffectHandler for FakeHandler {
        async fn discover(&self) -> Result<Store, String> {
            self.discover_result.clone()
        }

        /// Guess a value following the `network` value, if any
        async fn guess(&self, mut store: Store) -> Result<Store, String> {
            if let Some(network) = store.get("network").map(|entry| entry.value.clone()) {
                store.set("guessed", &format!("for {network}"), Origin::Guessed);
            }
            Ok(store)
        }

        async fn validate(&self, _store: Store) -> Result<(), Vec<FieldError>> {
            self.validate_results.lock().unwrap().pop_front().unwrap_or(Ok(()))
        }

        async fn export_to_artifact(&self, _store: Store) -> Result<(), String> {
            self.export_result.clone()
        }
    }

    struct FakeUserInterface {
        review_aborts: bool,
        review_failure: Option<String>,
        /// Value edited by the user in each review, in order, interrupting the review
        review_edits: Mutex<VecDeque<(&'static str, &'static str)>>,
        received_review_stores: Mutex<Vec<Store>>,
        received_review_errors: Mutex<Vec<Vec<FieldError>>>,
        received_review_notices: Mutex<Vec<Option<String>>>,
        show_result_failure: Option<String>,
    }

    impl FakeUserInterface {
        fn succeeding() -> Self {
            Self {
                review_aborts: false,
                review_failure: None,
                review_edits: Mutex::new(VecDeque::new()),
                received_review_stores: Mutex::new(vec![]),
                received_review_errors: Mutex::new(vec![]),
                received_review_notices: Mutex::new(vec![]),
                show_result_failure: None,
            }
        }
    }

    #[async_trait]
    impl UserInterface for FakeUserInterface {
        async fn review(
            &self,
            mut store: Store,
            errors: Vec<FieldError>,
            notice: Option<String>,
        ) -> Result<ReviewOutcome, String> {
            self.received_review_stores.lock().unwrap().push(store.clone());
            self.received_review_errors.lock().unwrap().push(errors);
            self.received_review_notices.lock().unwrap().push(notice);
            if let Some((key, value)) = self.review_edits.lock().unwrap().pop_front() {
                store.set(key, value, Origin::User);
                return Ok(ReviewOutcome::Edited(store));
            }
            if let Some(reason) = &self.review_failure {
                Err(reason.clone())
            } else if self.review_aborts {
                Ok(ReviewOutcome::Aborted)
            } else {
                Ok(ReviewOutcome::Confirmed(store))
            }
        }

        async fn show_result(&self) -> Result<(), String> {
            match &self.show_result_failure {
                Some(reason) => Err(reason.clone()),
                None => Ok(()),
            }
        }
    }

    #[tokio::test]
    async fn run_returns_completed_when_all_effects_succeed() {
        let result = run(&FakeHandler::succeeding(), &FakeUserInterface::succeeding()).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
    }

    #[tokio::test]
    async fn run_returns_aborted_when_the_user_aborts_the_review() {
        let user_interface = FakeUserInterface {
            review_aborts: true,
            ..FakeUserInterface::succeeding()
        };

        let result = run(&FakeHandler::succeeding(), &user_interface).await;

        assert_eq!(Ok(RunOutcome::Aborted), result);
    }

    #[tokio::test]
    async fn run_returns_failure_reason_when_the_review_fails() {
        let user_interface = FakeUserInterface {
            review_failure: Some("no terminal".to_string()),
            ..FakeUserInterface::succeeding()
        };

        let result = run(&FakeHandler::succeeding(), &user_interface).await;

        assert_eq!(Err("no terminal".to_string()), result);
    }

    #[tokio::test]
    async fn run_returns_failure_reason_when_an_effect_fails() {
        let handler = FakeHandler {
            export_result: Err("disk full".to_string()),
            ..FakeHandler::succeeding()
        };

        let result = run(&handler, &FakeUserInterface::succeeding()).await;

        assert_eq!(Err("disk full".to_string()), result);
    }

    #[tokio::test]
    async fn run_reviews_empty_values_with_the_discovery_failure_as_notice() {
        let handler = FakeHandler {
            discover_result: Err("no cardano node".to_string()),
            ..FakeHandler::succeeding()
        };
        let user_interface = FakeUserInterface::succeeding();

        let result = run(&handler, &user_interface).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
        assert_eq!(
            vec![Store::default()],
            *user_interface.received_review_stores.lock().unwrap()
        );
        assert_eq!(
            vec![Some("no cardano node".to_string())],
            *user_interface.received_review_notices.lock().unwrap()
        );
    }

    #[tokio::test]
    async fn run_tells_the_discovery_failure_notice_only_in_the_first_review() {
        let handler = FakeHandler {
            discover_result: Err("no cardano node".to_string()),
            ..FakeHandler::succeeding()
        };
        let user_interface = FakeUserInterface {
            review_edits: Mutex::new(VecDeque::from([("network", "preprod")])),
            ..FakeUserInterface::succeeding()
        };

        let result = run(&handler, &user_interface).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
        assert_eq!(
            vec![Some("no cardano node".to_string()), None],
            *user_interface.received_review_notices.lock().unwrap()
        );
    }

    #[tokio::test]
    async fn run_reviews_without_notice_when_the_discovery_succeeds() {
        let user_interface = FakeUserInterface::succeeding();

        let result = run(&FakeHandler::succeeding(), &user_interface).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
        assert_eq!(
            vec![None],
            *user_interface.received_review_notices.lock().unwrap()
        );
    }

    #[tokio::test]
    async fn run_reviews_the_guessed_values_with_their_validation_errors() {
        let validation_errors = vec![FieldError::new("key", "invalid field")];
        let handler = FakeHandler {
            validate_results: Mutex::new(VecDeque::from([Err(validation_errors.clone())])),
            ..FakeHandler::succeeding()
        };
        let user_interface = FakeUserInterface::succeeding();

        let result = run(&handler, &user_interface).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
        assert_eq!(
            vec![validation_errors],
            *user_interface.received_review_errors.lock().unwrap()
        );
    }

    #[tokio::test]
    async fn run_reviews_again_with_errors_when_validation_fails() {
        let validation_errors = vec![FieldError::new("key", "invalid field")];
        let handler = FakeHandler {
            validate_results: Mutex::new(VecDeque::from([Ok(()), Err(validation_errors.clone())])),
            ..FakeHandler::succeeding()
        };
        let user_interface = FakeUserInterface::succeeding();

        let result = run(&handler, &user_interface).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
        assert_eq!(
            vec![vec![], validation_errors],
            *user_interface.received_review_errors.lock().unwrap()
        );
    }

    #[tokio::test]
    async fn run_reviews_again_the_values_guessed_again_after_an_edit_in_the_review() {
        let user_interface = FakeUserInterface {
            review_edits: Mutex::new(VecDeque::from([("network", "preprod")])),
            ..FakeUserInterface::succeeding()
        };

        let result = run(&FakeHandler::succeeding(), &user_interface).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
        let stores = user_interface.received_review_stores.lock().unwrap();
        assert_eq!(2, stores.len(), "Expected two reviews, got {stores:?}");
        assert_eq!(
            Some("for preprod"),
            stores[1].get("guessed").map(|entry| entry.value.as_str())
        );
    }

    #[tokio::test]
    async fn run_reviews_once_when_the_user_confirms_without_edit() {
        let user_interface = FakeUserInterface::succeeding();

        let result = run(&FakeHandler::succeeding(), &user_interface).await;

        assert_eq!(Ok(RunOutcome::Completed), result);
        assert_eq!(
            1,
            user_interface.received_review_stores.lock().unwrap().len()
        );
    }

    #[tokio::test]
    async fn run_returns_failure_reason_when_the_result_display_fails() {
        let user_interface = FakeUserInterface {
            show_result_failure: Some("no terminal".to_string()),
            ..FakeUserInterface::succeeding()
        };

        let result = run(&FakeHandler::succeeding(), &user_interface).await;

        assert_eq!(Err("no terminal".to_string()), result);
    }
}
