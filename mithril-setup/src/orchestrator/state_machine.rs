//! State machine of the orchestrator

use crate::schema::FieldError;
use crate::store::Store;

/// States of the orchestrator
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Starting point
    Idle,

    /// Discovering fields's values from the environment
    Discovering,

    /// Guessing fields's values from the previous discovering state, then checking their integrity
    Guessing {
        /// Store the values are guessed from, then the guessed store
        store: Store,
        /// Message told to the user in the next review, ie: why the discovery failed
        notice: Option<String>,
    },

    /// Interacting with the user to confirm or modify the values
    Reviewing(Store),

    /// Checking the integrity of the reviewed values
    Validating(Store),

    /// Saving the values to the desired output
    Saving(Store),

    /// Showing the result of the saved values
    ShowingResult,

    /// Final state, the orchestrator has finished its work
    Done,

    /// Error state, the orchestrator has failed to complete its work
    Failed(String),

    /// Final state, the user aborted the flow
    Aborted,
}

/// Events to transition to another state
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The user started the flow
    Started,

    /// The environment has been discovered, or the reason of its failure
    Discovered(Result<Store, String>),

    /// Fields values have been guessed from the discovered ones, or the reason of its failure
    Guessed(Result<Store, String>),

    /// The user reviewed and confirmed the store, or the reason of the review failure
    Reviewed(Result<Store, String>),

    /// The user changed, in the review, a value that other values are guessed from
    Edited(Store),

    /// The reviewed store is valid, or the list of validation errors
    Validated(Result<(), Vec<FieldError>>),

    /// The Store saving finished, or the reason of its failure
    Saved(Result<(), String>),

    /// The user closed the result, or the reason of its display failure
    ResultShown(Result<(), String>),

    /// The user aborted the flow
    Aborted,
}

/// Description of the I/O requested by the core, performed by the shell
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Discover the fields's values from the environment
    Discover,

    /// Guess the fields's values from the discovered ones
    Guess(Store),

    /// Interact with the user to confirm or modify the values
    Review {
        /// Store to review
        store: Store,
        /// Validation errors of the store values
        errors: Vec<FieldError>,
        /// Message told to the user when the review starts, ie: why the discovery failed
        notice: Option<String>,
    },

    /// Check the integrity of the values
    Validate(Store),

    /// Save the values to the desired output
    Save(Store),

    /// Show the result of the saved values to the user
    ShowResult,
}

/// Transition function to move from one state to another based on the event
pub fn transition(state: &State, event: Event) -> Result<(State, Option<Effect>), String> {
    match (state, event) {
        (State::Idle, Event::Started) => Ok((State::Discovering, Some(Effect::Discover))),

        (State::Discovering, Event::Discovered(Ok(store))) => Ok((
            State::Guessing {
                store: store.clone(),
                notice: None,
            },
            Some(Effect::Guess(store)),
        )),

        // The discovery is only a help: the values are guessed from an empty store, then reviewed
        // with the reason of the failure told to the user
        (State::Discovering, Event::Discovered(Err(reason))) => Ok((
            State::Guessing {
                store: Store::default(),
                notice: Some(reason),
            },
            Some(Effect::Guess(Store::default())),
        )),

        (State::Guessing { notice, .. }, Event::Guessed(Ok(store))) => Ok((
            State::Guessing {
                store: store.clone(),
                notice: notice.clone(),
            },
            Some(Effect::Validate(store)),
        )),

        (State::Guessing { .. }, Event::Guessed(Err(reason))) => Ok((State::Failed(reason), None)),

        (State::Guessing { store, notice }, Event::Validated(result)) => Ok((
            State::Reviewing(store.clone()),
            Some(Effect::Review {
                store: store.clone(),
                errors: result.err().unwrap_or_default(),
                notice: notice.clone(),
            }),
        )),

        (State::Reviewing(_), Event::Reviewed(Ok(store))) => Ok((
            State::Validating(store.clone()),
            Some(Effect::Validate(store)),
        )),

        // The values guessed from the edited value are guessed again, then reviewed again, without
        // the notice already told to the user
        (State::Reviewing(_), Event::Edited(store)) => Ok((
            State::Guessing {
                store: store.clone(),
                notice: None,
            },
            Some(Effect::Guess(store)),
        )),

        (State::Reviewing(_), Event::Reviewed(Err(reason))) => Ok((State::Failed(reason), None)),

        (State::Validating(store), Event::Validated(Ok(()))) => Ok((
            State::Saving(store.clone()),
            Some(Effect::Save(store.clone())),
        )),

        (State::Validating(store), Event::Validated(Err(errors))) => Ok((
            State::Reviewing(store.clone()),
            Some(Effect::Review {
                store: store.clone(),
                errors,
                notice: None,
            }),
        )),

        (State::Saving(_), Event::Saved(Ok(()))) => {
            Ok((State::ShowingResult, Some(Effect::ShowResult)))
        }

        (State::Saving(_), Event::Saved(Err(reason))) => Ok((State::Failed(reason), None)),

        (State::ShowingResult, Event::ResultShown(Ok(()))) => Ok((State::Done, None)),

        (State::ShowingResult, Event::ResultShown(Err(reason))) => {
            Ok((State::Failed(reason), None))
        }

        (State::Done | State::Failed(_) | State::Aborted, Event::Aborted) => Err(format!(
            "{:?} is not accepted in final state {state:?}",
            Event::Aborted
        )),

        (_, Event::Aborted) => Ok((State::Aborted, None)),

        (state, event) => Err(format!("{event:?} is not accepted in {state:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::default()
    }

    #[test]
    fn idle_started_goes_to_discovering_and_requests_discovery() {
        let result = transition(&State::Idle, Event::Started);

        assert_eq!(Ok((State::Discovering, Some(Effect::Discover))), result);
    }

    fn guessing(notice: Option<&str>) -> State {
        State::Guessing {
            store: store(),
            notice: notice.map(str::to_string),
        }
    }

    #[test]
    fn discovering_discovered_ok_goes_to_guessing_without_notice_and_requests_guess() {
        let result = transition(&State::Discovering, Event::Discovered(Ok(store())));

        assert_eq!(Ok((guessing(None), Some(Effect::Guess(store())))), result);
    }

    #[test]
    fn discovering_discovered_err_goes_to_guessing_an_empty_store_with_the_reason_as_notice() {
        let result = transition(
            &State::Discovering,
            Event::Discovered(Err("boom".to_string())),
        );

        assert_eq!(
            Ok((
                State::Guessing {
                    store: Store::default(),
                    notice: Some("boom".to_string()),
                },
                Some(Effect::Guess(Store::default()))
            )),
            result
        );
    }

    #[test]
    fn guessing_guessed_ok_stays_in_guessing_with_its_notice_and_requests_validation() {
        for notice in [None, Some("boom")] {
            let result = transition(&guessing(notice), Event::Guessed(Ok(store())));

            assert_eq!(
                Ok((guessing(notice), Some(Effect::Validate(store())))),
                result,
                "for {notice:?}"
            );
        }
    }

    #[test]
    fn guessing_guessed_err_goes_to_failed() {
        let result = transition(&guessing(None), Event::Guessed(Err("boom".to_string())));

        assert_eq!(Ok((State::Failed("boom".to_string()), None)), result);
    }

    #[test]
    fn guessing_validated_ok_goes_to_reviewing_and_requests_review_without_errors() {
        let result = transition(&guessing(None), Event::Validated(Ok(())));

        assert_eq!(
            Ok((
                State::Reviewing(store()),
                Some(Effect::Review {
                    store: store(),
                    errors: vec![],
                    notice: None,
                })
            )),
            result
        );
    }

    #[test]
    fn guessing_validated_err_goes_to_reviewing_and_requests_review_with_errors() {
        let errors = vec![FieldError::new("key", "invalid field")];
        let result = transition(&guessing(None), Event::Validated(Err(errors.clone())));

        assert_eq!(
            Ok((
                State::Reviewing(store()),
                Some(Effect::Review {
                    store: store(),
                    errors,
                    notice: None,
                })
            )),
            result
        );
    }

    #[test]
    fn guessing_validated_requests_review_with_the_notice() {
        let result = transition(&guessing(Some("boom")), Event::Validated(Ok(())));

        assert_eq!(
            Ok((
                State::Reviewing(store()),
                Some(Effect::Review {
                    store: store(),
                    errors: vec![],
                    notice: Some("boom".to_string()),
                })
            )),
            result
        );
    }

    #[test]
    fn reviewing_reviewed_goes_to_validating_and_requests_validation() {
        let result = transition(&State::Reviewing(store()), Event::Reviewed(Ok(store())));

        assert_eq!(
            Ok((State::Validating(store()), Some(Effect::Validate(store())))),
            result
        );
    }

    #[test]
    fn reviewing_edited_goes_to_guessing_without_notice_and_requests_guess() {
        let result = transition(&State::Reviewing(store()), Event::Edited(store()));

        assert_eq!(Ok((guessing(None), Some(Effect::Guess(store())))), result);
    }

    #[test]
    fn reviewing_reviewed_err_goes_to_failed() {
        let result = transition(
            &State::Reviewing(store()),
            Event::Reviewed(Err("boom".to_string())),
        );

        assert_eq!(Ok((State::Failed("boom".to_string()), None)), result);
    }

    #[test]
    fn validating_validated_ok_goes_to_saving_and_requests_save() {
        let result = transition(&State::Validating(store()), Event::Validated(Ok(())));

        assert_eq!(
            Ok((State::Saving(store()), Some(Effect::Save(store())))),
            result
        );
    }

    #[test]
    fn validating_validated_err_goes_back_to_reviewing_with_errors() {
        let errors = vec![FieldError::new("key", "invalid field")];
        let result = transition(
            &State::Validating(store()),
            Event::Validated(Err(errors.clone())),
        );

        assert_eq!(
            Ok((
                State::Reviewing(store()),
                Some(Effect::Review {
                    store: store(),
                    errors,
                    notice: None,
                })
            )),
            result
        );
    }

    #[test]
    fn saving_saved_ok_goes_to_showing_result_and_requests_result_display() {
        let result = transition(&State::Saving(store()), Event::Saved(Ok(())));

        assert_eq!(Ok((State::ShowingResult, Some(Effect::ShowResult))), result);
    }

    #[test]
    fn saving_saved_err_goes_to_failed() {
        let result = transition(
            &State::Saving(store()),
            Event::Saved(Err("boom".to_string())),
        );

        assert_eq!(Ok((State::Failed("boom".to_string()), None)), result);
    }

    #[test]
    fn showing_result_result_shown_ok_goes_to_done() {
        let result = transition(&State::ShowingResult, Event::ResultShown(Ok(())));

        assert_eq!(Ok((State::Done, None)), result);
    }

    #[test]
    fn showing_result_result_shown_err_goes_to_failed() {
        let result = transition(
            &State::ShowingResult,
            Event::ResultShown(Err("boom".to_string())),
        );

        assert_eq!(Ok((State::Failed("boom".to_string()), None)), result);
    }

    #[test]
    fn aborted_goes_to_aborted_from_any_non_final_state() {
        for state in [
            State::Idle,
            State::Discovering,
            guessing(None),
            State::Reviewing(store()),
            State::Validating(store()),
            State::Saving(store()),
            State::ShowingResult,
        ] {
            let result = transition(&state, Event::Aborted);

            assert_eq!(Ok((State::Aborted, None)), result, "from {state:?}");
        }
    }

    #[test]
    fn aborted_is_rejected_from_final_states() {
        for state in [State::Done, State::Failed("boom".to_string()), State::Aborted] {
            let result = transition(&state, Event::Aborted);

            assert!(
                result.is_err(),
                "Expected Err from {state:?}, got {result:?}"
            );
        }
    }

    #[test]
    fn unexpected_event_is_rejected() {
        let result = transition(&State::Idle, Event::Saved(Ok(())));

        assert!(result.is_err(), "Expected Err, got {result:?}");
    }
}
