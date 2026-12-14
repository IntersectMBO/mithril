//! Pure model of the review table

use crate::runner::ReviewOutcome;
use crate::schema::{FieldError, FieldSpec};
use crate::store::{Origin, Store};

/// Actions the user can perform on the review table
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Select the previous row, or go back to the selected row from a button
    Up,

    /// Select the next row, or focus the `Continue` button from the last row
    Down,

    /// Move the cursor one character to the left, or focus the `Abort` button from a button
    Left,

    /// Move the cursor one character to the right, or focus the `Continue` button from a button
    Right,

    /// Focus the `Continue` button
    FocusContinue,

    /// Focus the `Abort` button
    FocusAbort,

    /// Start editing the selected row
    Edit,

    /// Type a character at the cursor
    Input(char),

    /// Insert a pasted text at the cursor, without its control characters (e.g. newlines)
    Paste(String),

    /// Remove the character before the cursor
    Backspace,

    /// Remove the character under the cursor
    Delete,

    /// Remove the word before the cursor
    DeleteWordBackward,

    /// Remove the word after the cursor
    DeleteWordForward,

    /// Move the cursor to the start of the word before it
    MoveWordBackward,

    /// Move the cursor to the end of the word after it
    MoveWordForward,

    /// Move the cursor to the start of the edited value
    Home,

    /// Move the cursor to the end of the edited value
    End,

    /// Save the edited value
    Save,

    /// Cancel the edition, discarding the edited value
    Cancel,

    /// Confirm the reviewed values, ending the review unless a value is in error
    Confirm,

    /// Close the errors popup and select the row of the chosen field
    GoToField,

    /// Close the errors popup and go back to the `Continue` button
    ClosePopup,

    /// Abort the review
    Abort,
}

/// Interaction mode of the review table
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Moving between rows
    Navigating,

    /// Editing the value of the selected row
    Editing {
        /// Value being edited
        buffer: String,

        /// Position of the cursor in the buffer, in characters
        cursor: usize,
    },

    /// Focusing a button below the table
    OnButton(Button),

    /// Listing the fields in error in a popup, opened when confirming values in error
    ErrorsPopup {
        /// Position of the chosen field in the list of the rows in error
        selected: usize,
    },

    /// Telling the user a message in a popup, ie: why the discovery failed, opened when the
    /// review starts
    NoticePopup {
        /// Message told to the user
        message: String,
    },
}

/// Buttons below the review table
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Abort the review
    Abort,

    /// Confirm the reviewed values
    Continue,
}

/// A row of the review table
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Key of the value in the store
    pub key: &'static str,

    /// Short name of the value
    pub label: &'static str,

    /// Help text of the value
    pub description: &'static str,

    /// Raw value, if set
    pub value: Option<String>,

    /// Where the value comes from, if set
    pub origin: Option<Origin>,

    /// Errors found on the value
    pub errors: Vec<String>,
}

/// Status of a row value
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The value is set and has no error
    Ok,

    /// The value is unset and has no error (it is optional)
    NotSet,

    /// The value is unset but mandatory
    Missing,

    /// The value is set and has errors
    Invalid,
}

impl Row {
    /// Status of the row value, from its errors
    pub fn status(&self) -> Status {
        match (&self.value, self.errors.is_empty()) {
            (Some(_), true) => Status::Ok,
            (None, true) => Status::NotSet,
            (None, false) => Status::Missing,
            (Some(_), false) => Status::Invalid,
        }
    }
}

/// Model of the review table
pub struct ReviewModel {
    specs: Vec<FieldSpec>,
    store: Store,
    errors: Vec<FieldError>,
    guess_keys: Vec<&'static str>,
    selected: usize,
    mode: Mode,
}

impl ReviewModel {
    /// Create a model reviewing the store values described by the specs
    pub fn new(specs: Vec<FieldSpec>, store: Store, errors: Vec<FieldError>) -> Self {
        Self {
            specs,
            store,
            errors,
            guess_keys: vec![],
            selected: 0,
            mode: Mode::Navigating,
        }
    }

    /// End the review as [ReviewOutcome::Edited] when the value of one of the given keys is
    /// changed, so that the values guessed from it are guessed again
    pub fn with_guess_keys(mut self, guess_keys: &[&'static str]) -> Self {
        self.guess_keys = guess_keys.to_vec();
        self
    }

    /// Start the review with the given message told in a popup, closed to review the values
    pub fn with_notice(mut self, message: &str) -> Self {
        self.mode = Mode::NoticePopup {
            message: message.to_string(),
        };
        self
    }

    /// Start the review on the given row, or on the last one when it is out of the table
    pub fn with_selected(mut self, selected: usize) -> Self {
        self.selected = selected.min(self.specs.len().saturating_sub(1));
        self
    }

    /// Indexes of the rows with an error, in rows order
    pub fn rows_in_error(&self) -> Vec<usize> {
        self.specs
            .iter()
            .enumerate()
            .filter(|(_, spec)| self.errors.iter().any(|error| error.key == spec.key))
            .map(|(index, _)| index)
            .collect()
    }

    /// Current interaction mode
    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    /// Index of the selected row
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Apply the action, returns the outcome when the review is over
    pub fn update(&mut self, action: Action) -> Option<ReviewOutcome> {
        if action == Action::Abort {
            return Some(ReviewOutcome::Aborted);
        }

        match self.mode {
            Mode::Navigating => {
                self.update_navigating(action);
                None
            }
            Mode::Editing { .. } => self.update_editing(action),
            Mode::OnButton(_) => self.update_on_button(action),
            Mode::ErrorsPopup { .. } => {
                self.update_errors_popup(action);
                None
            }
            Mode::NoticePopup { .. } => {
                if action == Action::ClosePopup {
                    self.mode = Mode::Navigating;
                }
                None
            }
        }
    }

    fn update_navigating(&mut self, action: Action) {
        match action {
            Action::Up if self.selected > 0 => self.selected -= 1,
            Action::Down if self.selected + 1 < self.specs.len() => self.selected += 1,
            Action::Down | Action::FocusContinue => self.mode = Mode::OnButton(Button::Continue),
            Action::FocusAbort => self.mode = Mode::OnButton(Button::Abort),
            Action::Edit => self.start_editing_selected_value(),
            _ => {}
        }
    }

    fn update_on_button(&mut self, action: Action) -> Option<ReviewOutcome> {
        match action {
            Action::Up => self.mode = Mode::Navigating,
            Action::Left | Action::FocusAbort => self.mode = Mode::OnButton(Button::Abort),
            Action::Right | Action::FocusContinue => self.mode = Mode::OnButton(Button::Continue),
            // Values in error must be fixed first: list them instead of ending
            Action::Confirm if self.rows_in_error().is_empty() => {
                return Some(ReviewOutcome::Confirmed(self.store.clone()));
            }
            Action::Confirm => self.mode = Mode::ErrorsPopup { selected: 0 },
            _ => {}
        }

        None
    }

    fn update_errors_popup(&mut self, action: Action) {
        let rows_in_error = self.rows_in_error();
        let Mode::ErrorsPopup { selected } = &mut self.mode else {
            return;
        };

        match action {
            Action::Up if *selected > 0 => *selected -= 1,
            Action::Down if *selected + 1 < rows_in_error.len() => *selected += 1,
            Action::GoToField => {
                if let Some(row) = rows_in_error.get(*selected) {
                    self.selected = *row;
                }
                self.mode = Mode::Navigating;
            }
            Action::ClosePopup => self.mode = Mode::OnButton(Button::Continue),
            _ => {}
        }
    }

    fn update_editing(&mut self, action: Action) -> Option<ReviewOutcome> {
        let Mode::Editing { buffer, cursor } = &mut self.mode else {
            return None;
        };

        match action {
            Action::Save => {
                let value = std::mem::take(buffer);
                let changed = self.save_selected_value(&value);
                self.mode = Mode::Navigating;

                // Other values are guessed from this one: they must be guessed again
                if changed && self.is_selected_a_guess_key() {
                    self.demote_the_other_guess_keys();
                    return Some(ReviewOutcome::Edited(self.store.clone()));
                }
            }
            Action::Cancel => self.mode = Mode::Navigating,
            action => edit_buffer(buffer, cursor, action),
        }

        None
    }

    fn is_selected_a_guess_key(&self) -> bool {
        self.specs
            .get(self.selected)
            .is_some_and(|spec| self.guess_keys.contains(&spec.key))
    }

    /// Turn the user values of the guess keys other than the selected one into guessed values
    ///
    /// The selected key is then the only guess key set by the user: the guess follows the value
    /// the user changed last, even if the user changed another guess key before.
    fn demote_the_other_guess_keys(&mut self) {
        let selected_key = self.specs.get(self.selected).map(|spec| spec.key);

        for key in self.guess_keys.iter().filter(|key| Some(**key) != selected_key) {
            if let Some(entry) = self.store.get(key).filter(|entry| entry.origin == Origin::User) {
                let value = entry.value.clone();
                self.store.set(key, &value, Origin::Guessed);
            }
        }
    }

    /// Start editing the value of the selected row, with the cursor at its end
    fn start_editing_selected_value(&mut self) {
        if let Some(spec) = self.specs.get(self.selected) {
            let buffer = self
                .store
                .get(spec.key)
                .map(|entry| entry.value.clone())
                .unwrap_or_default();
            let cursor = buffer.chars().count();
            self.mode = Mode::Editing { buffer, cursor };
        }
    }

    /// Set (or unset if empty) the value of the selected row and re-check it, returns whether the
    /// value changed
    ///
    /// An unchanged value keeps its origin: saving without editing does not make it a user value.
    fn save_selected_value(&mut self, value: &str) -> bool {
        let Some(spec) = self.specs.get(self.selected) else {
            return false;
        };
        let new_value = (!value.is_empty()).then_some(value);
        let changed = self.store.get(spec.key).map(|entry| entry.value.as_str()) != new_value;

        if changed {
            match new_value {
                Some(value) => self.store.set(spec.key, value, Origin::User),
                None => self.store.unset(spec.key),
            }
        }

        self.errors.retain(|error| error.key != spec.key);
        if let Err(errors) = spec.check(new_value) {
            self.errors.extend(errors);
        }

        changed
    }

    /// Rows of the table, one per spec in specs order
    pub fn rows(&self) -> Vec<Row> {
        self.specs
            .iter()
            .map(|spec| {
                let entry = self.store.get(spec.key);
                Row {
                    key: spec.key,
                    label: spec.label,
                    description: spec.description,
                    value: entry.map(|entry| entry.value.clone()),
                    origin: entry.map(|entry| entry.origin),
                    errors: self
                        .errors
                        .iter()
                        .filter(|error| error.key == spec.key)
                        .map(|error| error.message.clone())
                        .collect(),
                }
            })
            .collect()
    }
}

/// Apply a text editing action to the buffer and its cursor, other actions are ignored
fn edit_buffer(buffer: &mut String, cursor: &mut usize, action: Action) {
    let length = buffer.chars().count();

    match action {
        Action::Input(character) => {
            buffer.insert(byte_index(buffer, *cursor), character);
            *cursor += 1;
        }
        Action::Paste(text) => {
            let text: String = text.chars().filter(|character| !character.is_control()).collect();
            buffer.insert_str(byte_index(buffer, *cursor), &text);
            *cursor += text.chars().count();
        }
        Action::Backspace if *cursor > 0 => {
            *cursor -= 1;
            buffer.remove(byte_index(buffer, *cursor));
        }
        Action::Delete if *cursor < length => {
            buffer.remove(byte_index(buffer, *cursor));
        }
        Action::DeleteWordBackward => {
            let start = previous_word_start(buffer, *cursor);
            buffer.replace_range(byte_index(buffer, start)..byte_index(buffer, *cursor), "");
            *cursor = start;
        }
        Action::DeleteWordForward => {
            let end = next_word_end(buffer, *cursor);
            buffer.replace_range(byte_index(buffer, *cursor)..byte_index(buffer, end), "");
        }
        Action::Left if *cursor > 0 => *cursor -= 1,
        Action::Right if *cursor < length => *cursor += 1,
        Action::MoveWordBackward => *cursor = previous_word_start(buffer, *cursor),
        Action::MoveWordForward => *cursor = next_word_end(buffer, *cursor),
        Action::Home => *cursor = 0,
        Action::End => *cursor = length,
        _ => {}
    }
}

/// Position of the start of the word before the cursor
fn previous_word_start(buffer: &str, cursor: usize) -> usize {
    cursor - word_length(buffer[..byte_index(buffer, cursor)].chars().rev())
}

/// Position of the end of the word after the cursor
fn next_word_end(buffer: &str, cursor: usize) -> usize {
    cursor + word_length(buffer.chars().skip(cursor))
}

/// Number of characters of the first word of `chars`
///
/// Like in the fish shell, a word is a run of characters of the same kind: either alphanumeric
/// characters or separators (non-alphanumeric characters), e.g. `/abc//test` is made of the
/// words `/`, `abc`, `//` and `test`.
fn word_length(chars: impl Iterator<Item = char>) -> usize {
    let mut chars = chars.peekable();
    let Some(is_alphanumeric) = chars.peek().map(|c| c.is_alphanumeric()) else {
        return 0;
    };

    chars.take_while(|c| c.is_alphanumeric() == is_alphanumeric).count()
}

/// Byte index in the buffer of the character at the given position, or the buffer length past its end
fn byte_index(buffer: &str, position: usize) -> usize {
    buffer
        .char_indices()
        .nth(position)
        .map(|(index, _)| index)
        .unwrap_or(buffer.len())
}

#[cfg(test)]
mod tests {
    use crate::schema::Presence;

    use super::*;

    fn spec(key: &'static str, label: &'static str) -> FieldSpec {
        FieldSpec {
            key,
            label,
            description: "description",
            presence: Presence::Required,
            rules: vec![],
            default: None,
        }
    }

    #[test]
    fn rows_follow_specs_order_with_store_values_and_errors() {
        let mut store = Store::default();
        store.set("b", "value b", Origin::Discovered);
        let errors = vec![
            FieldError::new("a", "A is required"),
            FieldError::new("b", "first"),
            FieldError::new("b", "second"),
        ];

        let model = ReviewModel::new(vec![spec("a", "A"), spec("b", "B")], store, errors);

        assert_eq!(
            vec![
                Row {
                    key: "a",
                    label: "A",
                    description: "description",
                    value: None,
                    origin: None,
                    errors: vec!["A is required".to_string()],
                },
                Row {
                    key: "b",
                    label: "B",
                    description: "description",
                    value: Some("value b".to_string()),
                    origin: Some(Origin::Discovered),
                    errors: vec!["first".to_string(), "second".to_string()],
                },
            ],
            model.rows()
        );
    }

    mod status {
        use super::*;

        fn row(value: Option<&str>, errors: &[&str]) -> Row {
            Row {
                key: "a",
                label: "A",
                description: "description",
                value: value.map(str::to_string),
                origin: value.map(|_| Origin::Discovered),
                errors: errors.iter().map(|error| error.to_string()).collect(),
            }
        }

        #[test]
        fn set_value_without_error_is_ok() {
            assert_eq!(Status::Ok, row(Some("value"), &[]).status());
        }

        #[test]
        fn unset_value_without_error_is_not_set() {
            assert_eq!(Status::NotSet, row(None, &[]).status());
        }

        #[test]
        fn unset_value_with_errors_is_missing() {
            assert_eq!(Status::Missing, row(None, &["A is required"]).status());
        }

        #[test]
        fn set_value_with_errors_is_invalid() {
            assert_eq!(Status::Invalid, row(Some("value"), &["invalid"]).status());
        }
    }

    mod errors_popup {
        use super::*;

        /// Model with the rows "b" and "d" in error, its errors popup opened
        fn model_in_errors_popup() -> ReviewModel {
            let mut store = Store::default();
            store.set("a", "value", Origin::Discovered);
            store.set("c", "value", Origin::Discovered);
            let errors = vec![
                FieldError::new("b", "B is required"),
                FieldError::new("d", "D is required"),
            ];
            let mut model = ReviewModel::new(
                vec![spec("a", "A"), spec("b", "B"), spec("c", "C"), spec("d", "D")],
                store,
                errors,
            );
            model.update(Action::FocusContinue);
            model.update(Action::Confirm);
            model
        }

        #[test]
        fn rows_in_error_follow_rows_order() {
            assert_eq!(vec![1, 3], model_in_errors_popup().rows_in_error());
        }

        #[test]
        fn up_and_down_choose_a_field_within_the_popup() {
            let mut model = model_in_errors_popup();

            model.update(Action::Down);
            assert_eq!(&Mode::ErrorsPopup { selected: 1 }, model.mode());

            model.update(Action::Down);
            assert_eq!(&Mode::ErrorsPopup { selected: 1 }, model.mode());

            model.update(Action::Up);
            model.update(Action::Up);
            assert_eq!(&Mode::ErrorsPopup { selected: 0 }, model.mode());
        }

        #[test]
        fn go_to_field_closes_the_popup_and_selects_the_row_of_the_chosen_field() {
            let mut model = model_in_errors_popup();
            model.update(Action::Down);

            let outcome = model.update(Action::GoToField);

            assert_eq!(None, outcome);
            assert_eq!(&Mode::Navigating, model.mode());
            assert_eq!(3, model.selected());
        }

        #[test]
        fn close_popup_goes_back_to_the_continue_button() {
            let mut model = model_in_errors_popup();

            model.update(Action::ClosePopup);

            assert_eq!(&Mode::OnButton(Button::Continue), model.mode());
        }

        #[test]
        fn table_actions_are_ignored_in_the_popup() {
            let mut model = model_in_errors_popup();

            for action in [
                Action::Edit,
                Action::Input('a'),
                Action::Left,
                Action::Confirm,
                Action::FocusAbort,
            ] {
                assert_eq!(None, model.update(action.clone()), "{action:?}");
                assert_eq!(
                    &Mode::ErrorsPopup { selected: 0 },
                    model.mode(),
                    "{action:?}"
                );
            }
        }

        #[test]
        fn abort_works_in_the_popup() {
            let outcome = model_in_errors_popup().update(Action::Abort);

            assert_eq!(Some(ReviewOutcome::Aborted), outcome);
        }
    }

    mod helpers {
        use super::*;

        #[test]
        fn byte_index_of_a_position() {
            assert_eq!(0, byte_index("aéb", 0));
            assert_eq!(1, byte_index("aéb", 1));
            // 'é' takes two bytes
            assert_eq!(3, byte_index("aéb", 2));
        }

        #[test]
        fn byte_index_past_the_end_is_the_buffer_length() {
            assert_eq!(3, byte_index("aeb", 3));
            assert_eq!(3, byte_index("aeb", 10));
        }

        #[test]
        fn word_length_counts_the_first_run_of_characters_of_the_same_kind() {
            assert_eq!(0, word_length("".chars()));
            assert_eq!(3, word_length("ipc/node".chars()));
            assert_eq!(1, word_length("/ipc/node".chars()));
            assert_eq!(2, word_length("//ipc/node".chars()));
            assert_eq!(2, word_length("//".chars()));
            assert_eq!(3, word_length("été/".chars()));
        }

        #[test]
        fn previous_word_start_of_a_cursor() {
            assert_eq!(0, previous_word_start("/ipc/node", 0));
            assert_eq!(5, previous_word_start("/ipc/node", 9));
            assert_eq!(4, previous_word_start("/ipc/node", 5));
            assert_eq!(1, previous_word_start("/ipc/node", 3));
        }

        #[test]
        fn next_word_end_of_a_cursor() {
            assert_eq!(9, next_word_end("/ipc/node", 9));
            assert_eq!(1, next_word_end("/ipc/node", 0));
            assert_eq!(5, next_word_end("/ipc/node", 4));
            assert_eq!(4, next_word_end("/ipc/node", 2));
        }
    }

    mod navigation {
        use super::*;

        fn model_with_three_rows() -> ReviewModel {
            ReviewModel::new(
                vec![spec("a", "A"), spec("b", "B"), spec("c", "C")],
                Store::default(),
                vec![],
            )
        }

        #[test]
        fn first_row_is_selected_at_start() {
            assert_eq!(0, model_with_three_rows().selected());
        }

        #[test]
        fn down_selects_the_next_row() {
            let mut model = model_with_three_rows();

            let outcome = model.update(Action::Down);

            assert_eq!(None, outcome);
            assert_eq!(1, model.selected());
        }

        #[test]
        fn down_on_the_last_row_focuses_continue() {
            let mut model = model_with_three_rows();
            model.update(Action::Down);
            model.update(Action::Down);

            model.update(Action::Down);

            assert_eq!(2, model.selected());
            assert_eq!(&Mode::OnButton(Button::Continue), model.mode());
        }

        #[test]
        fn up_selects_the_previous_row() {
            let mut model = model_with_three_rows();
            model.update(Action::Down);

            let outcome = model.update(Action::Up);

            assert_eq!(None, outcome);
            assert_eq!(0, model.selected());
        }

        #[test]
        fn up_on_the_first_row_keeps_it_selected() {
            let mut model = model_with_three_rows();

            model.update(Action::Up);

            assert_eq!(0, model.selected());
        }
    }

    mod buttons {
        use super::*;

        fn model_with_two_rows() -> ReviewModel {
            ReviewModel::new(
                vec![spec("a", "A"), spec("b", "B")],
                Store::default(),
                vec![],
            )
        }

        #[test]
        fn focus_continue_from_the_table() {
            let mut model = model_with_two_rows();

            let outcome = model.update(Action::FocusContinue);

            assert_eq!(None, outcome);
            assert_eq!(&Mode::OnButton(Button::Continue), model.mode());
        }

        #[test]
        fn focus_abort_from_the_table() {
            let mut model = model_with_two_rows();

            let outcome = model.update(Action::FocusAbort);

            assert_eq!(None, outcome);
            assert_eq!(&Mode::OnButton(Button::Abort), model.mode());
        }

        #[test]
        fn focus_actions_switch_between_buttons() {
            let mut model = model_with_two_rows();
            model.update(Action::FocusContinue);

            model.update(Action::FocusAbort);
            assert_eq!(&Mode::OnButton(Button::Abort), model.mode());

            model.update(Action::FocusContinue);
            assert_eq!(&Mode::OnButton(Button::Continue), model.mode());
        }

        #[test]
        fn left_and_right_switch_between_buttons() {
            let mut model = model_with_two_rows();
            model.update(Action::FocusContinue);

            model.update(Action::Left);
            assert_eq!(&Mode::OnButton(Button::Abort), model.mode());

            model.update(Action::Left);
            assert_eq!(&Mode::OnButton(Button::Abort), model.mode());

            model.update(Action::Right);
            assert_eq!(&Mode::OnButton(Button::Continue), model.mode());

            model.update(Action::Right);
            assert_eq!(&Mode::OnButton(Button::Continue), model.mode());
        }

        #[test]
        fn up_goes_back_to_the_selected_row() {
            let mut model = model_with_two_rows();
            model.update(Action::Down);
            model.update(Action::FocusAbort);

            model.update(Action::Up);

            assert_eq!(&Mode::Navigating, model.mode());
            assert_eq!(1, model.selected());
        }

        #[test]
        fn row_actions_are_ignored_on_a_button() {
            let mut model = model_with_two_rows();
            model.update(Action::FocusContinue);

            for action in [Action::Down, Action::Edit, Action::Input('a')] {
                model.update(action.clone());

                assert_eq!(
                    &Mode::OnButton(Button::Continue),
                    model.mode(),
                    "{action:?}"
                );
                assert_eq!(0, model.selected(), "{action:?}");
            }
        }

        #[test]
        fn focus_actions_are_ignored_while_editing() {
            let mut model = model_with_two_rows();
            model.update(Action::Edit);

            model.update(Action::FocusContinue);
            model.update(Action::FocusAbort);

            assert!(
                matches!(model.mode(), Mode::Editing { .. }),
                "{:?}",
                model.mode()
            );
        }
    }

    mod editing {
        use crate::rules::integer_between;

        use super::*;

        fn port_field_spec() -> FieldSpec {
            FieldSpec {
                rules: vec![integer_between(1, 65535)],
                ..spec("port", "Port")
            }
        }

        fn model_with_port(initial_store_value: Option<&str>) -> ReviewModel {
            let mut store = Store::default();
            if let Some(value) = initial_store_value {
                store.set("port", value, Origin::Discovered);
            }

            ReviewModel::new(vec![port_field_spec()], store, vec![])
        }

        /// Editing mode with the cursor at the end of the buffer
        fn editing(buffer: &str) -> Mode {
            editing_at(buffer, buffer.chars().count())
        }

        fn editing_at(buffer: &str, cursor: usize) -> Mode {
            Mode::Editing {
                buffer: buffer.to_string(),
                cursor,
            }
        }

        /// Model editing the given port value
        fn editing_port(value: &str) -> ReviewModel {
            let mut model = model_with_port(Some(value));
            model.update(Action::Edit);
            model
        }

        fn port_row(model: &ReviewModel) -> Row {
            model.rows().remove(0)
        }

        #[test]
        fn navigating_at_start() {
            assert_eq!(&Mode::Navigating, model_with_port(None).mode());
        }

        #[test]
        fn edit_starts_editing_with_the_current_value() {
            let mut model = model_with_port(Some("3000"));

            let outcome = model.update(Action::Edit);

            assert_eq!(None, outcome);
            assert_eq!(&editing("3000"), model.mode());
        }

        #[test]
        fn edit_an_unset_value_starts_with_an_empty_buffer() {
            let mut model = model_with_port(None);

            model.update(Action::Edit);

            assert_eq!(&editing(""), model.mode());
        }

        #[test]
        fn input_and_backspace_change_the_buffer() {
            let mut model = model_with_port(Some("30"));
            model.update(Action::Edit);

            model.update(Action::Input('0'));
            model.update(Action::Input('1'));
            model.update(Action::Backspace);

            assert_eq!(&editing("300"), model.mode());
        }

        #[test]
        fn navigation_is_ignored_while_editing() {
            let mut model = ReviewModel::new(
                vec![spec("a", "A"), spec("b", "B")],
                Store::default(),
                vec![],
            );
            model.update(Action::Edit);

            model.update(Action::Down);

            assert_eq!(0, model.selected());
            assert_eq!(&editing(""), model.mode());
        }

        #[test]
        fn save_sets_the_buffer_as_a_user_value_and_stops_editing() {
            let mut model = model_with_port(Some("3000"));
            model.update(Action::Edit);
            model.update(Action::Input('1'));

            let outcome = model.update(Action::Save);

            assert_eq!(None, outcome);
            assert_eq!(&Mode::Navigating, model.mode());

            let row = port_row(&model);
            assert_eq!(Some("30001".to_string()), row.value);
            assert_eq!(Some(Origin::User), row.origin);
        }

        #[test]
        fn save_an_unchanged_buffer_keeps_the_origin_of_the_value() {
            let mut model = editing_port("3000");

            model.update(Action::Save);

            let row = port_row(&model);
            assert_eq!(Some("3000".to_string()), row.value);
            assert_eq!(Some(Origin::Discovered), row.origin);
        }

        #[test]
        fn save_a_buffer_edited_back_to_its_value_keeps_the_origin_of_the_value() {
            let mut model = editing_port("3000");
            model.update(Action::Input('1'));
            model.update(Action::Backspace);

            model.update(Action::Save);

            assert_eq!(Some(Origin::Discovered), port_row(&model).origin);
        }

        #[test]
        fn save_an_empty_buffer_unsets_the_value() {
            let mut model = model_with_port(Some("3"));
            model.update(Action::Edit);
            model.update(Action::Backspace);

            model.update(Action::Save);

            let row = port_row(&model);
            assert_eq!(None, row.value);
            assert_eq!(None, row.origin);
        }

        #[test]
        fn save_replaces_the_errors_of_the_field_with_its_check() {
            let mut model = ReviewModel::new(
                vec![port_field_spec()],
                Store::default(),
                vec![FieldError::new("port", "previous error")],
            );
            model.update(Action::Edit);
            model.update(Action::Input('0'));

            model.update(Action::Save);

            assert_eq!(
                vec![
                    "'0' is not an integer between 1 and 65535 (maximum value accepted)"
                        .to_string()
                ],
                port_row(&model).errors
            );
        }

        #[test]
        fn save_a_valid_value_clears_the_errors_of_the_field() {
            let mut model = ReviewModel::new(
                vec![port_field_spec()],
                Store::default(),
                vec![FieldError::new("port", "previous error")],
            );
            model.update(Action::Edit);
            model.update(Action::Input('8'));

            model.update(Action::Save);

            assert_eq!(Vec::<String>::new(), port_row(&model).errors);
        }

        #[test]
        fn cancel_stops_editing_without_changing_the_value() {
            let mut model = model_with_port(Some("3000"));
            model.update(Action::Edit);
            model.update(Action::Input('1'));

            let outcome = model.update(Action::Cancel);

            assert_eq!(None, outcome);
            assert_eq!(&Mode::Navigating, model.mode());

            let row = port_row(&model);
            assert_eq!(Some("3000".to_string()), row.value);
            assert_eq!(Some(Origin::Discovered), row.origin);
        }

        mod words {
            use super::*;

            #[test]
            fn delete_word_backward_removes_the_word_before_the_cursor() {
                let mut model = editing_port("/ipc/node.socket");

                model.update(Action::DeleteWordBackward);

                assert_eq!(&editing_at("/ipc/node.", 10), model.mode());
            }

            #[test]
            fn delete_word_backward_removes_only_the_separators_before_the_cursor() {
                let mut model = editing_port("/abc//");

                model.update(Action::DeleteWordBackward);

                assert_eq!(&editing_at("/abc", 4), model.mode());
            }

            #[test]
            fn delete_word_backward_keeps_the_text_after_the_cursor() {
                let mut model = editing_port("/ipc/node.socket");
                for _ in 0..="socket".len() {
                    model.update(Action::Left);
                }

                model.update(Action::DeleteWordBackward);

                assert_eq!(&editing_at("/ipc/.socket", 5), model.mode());
            }

            #[test]
            fn delete_word_backward_at_the_start_does_nothing() {
                let mut model = editing_port("/ipc");
                model.update(Action::Home);

                model.update(Action::DeleteWordBackward);

                assert_eq!(&editing_at("/ipc", 0), model.mode());
            }

            #[test]
            fn delete_word_forward_removes_the_word_after_the_cursor() {
                let mut model = editing_port("ipc/node");
                model.update(Action::Home);

                model.update(Action::DeleteWordForward);

                assert_eq!(&editing_at("/node", 0), model.mode());
            }

            #[test]
            fn delete_word_forward_removes_only_the_separators_after_the_cursor() {
                let mut model = editing_port("//ipc");
                model.update(Action::Home);

                model.update(Action::DeleteWordForward);

                assert_eq!(&editing_at("ipc", 0), model.mode());
            }

            #[test]
            fn delete_word_forward_keeps_the_text_before_the_cursor() {
                let mut model = editing_port("/ipc/node.socket");
                for _ in 0.."node.socket".len() {
                    model.update(Action::Left);
                }

                model.update(Action::DeleteWordForward);

                assert_eq!(&editing_at("/ipc/.socket", 5), model.mode());
            }

            #[test]
            fn delete_word_forward_at_the_end_does_nothing() {
                let mut model = editing_port("/ipc");

                model.update(Action::DeleteWordForward);

                assert_eq!(&editing_at("/ipc", 4), model.mode());
            }

            #[test]
            fn move_word_backward_moves_the_cursor_to_the_start_of_each_previous_word() {
                let mut model = editing_port("/ipc/node.socket");

                model.update(Action::MoveWordBackward);
                assert_eq!(&editing_at("/ipc/node.socket", 10), model.mode());

                model.update(Action::MoveWordBackward);
                assert_eq!(&editing_at("/ipc/node.socket", 9), model.mode());

                model.update(Action::MoveWordBackward);
                assert_eq!(&editing_at("/ipc/node.socket", 5), model.mode());
            }

            #[test]
            fn move_word_backward_at_the_start_does_nothing() {
                let mut model = editing_port("/ipc");
                model.update(Action::Home);

                model.update(Action::MoveWordBackward);

                assert_eq!(&editing_at("/ipc", 0), model.mode());
            }

            #[test]
            fn move_word_forward_moves_the_cursor_to_the_end_of_each_next_word() {
                let mut model = editing_port("/ipc/node.socket");
                model.update(Action::Home);

                model.update(Action::MoveWordForward);
                assert_eq!(&editing_at("/ipc/node.socket", 1), model.mode());

                model.update(Action::MoveWordForward);
                assert_eq!(&editing_at("/ipc/node.socket", 4), model.mode());

                model.update(Action::MoveWordForward);
                assert_eq!(&editing_at("/ipc/node.socket", 5), model.mode());
            }

            #[test]
            fn move_word_forward_at_the_end_does_nothing() {
                let mut model = editing_port("/ipc");

                model.update(Action::MoveWordForward);

                assert_eq!(&editing_at("/ipc", 4), model.mode());
            }

            #[test]
            fn delete_word_backward_removes_accented_letters_as_part_of_the_word() {
                let mut model = editing_port("/dossier/été2");

                model.update(Action::DeleteWordBackward);

                assert_eq!(&editing_at("/dossier/", 9), model.mode());
            }
        }

        mod paste {
            use super::*;

            #[test]
            fn paste_inserts_the_text_at_the_cursor_and_moves_it_after() {
                let mut model = editing_port("/ipc/socket");
                for _ in 0.."socket".len() {
                    model.update(Action::Left);
                }

                model.update(Action::Paste("node.".to_string()));

                assert_eq!(&editing_at("/ipc/node.socket", 10), model.mode());
            }

            #[test]
            fn paste_drops_the_newlines_and_other_control_characters() {
                let mut model = editing_port("");

                model.update(Action::Paste("/ipc/\tnode.socket\r\n".to_string()));

                assert_eq!(&editing_at("/ipc/node.socket", 16), model.mode());
            }

            #[test]
            fn paste_counts_multibyte_characters_as_one_cursor_step() {
                let mut model = editing_port("");

                model.update(Action::Paste("été".to_string()));

                assert_eq!(&editing_at("été", 3), model.mode());
            }

            #[test]
            fn paste_is_ignored_while_navigating() {
                let mut model = model_with_port(Some("3000"));

                model.update(Action::Paste("4000".to_string()));

                assert_eq!(&Mode::Navigating, model.mode());
                assert_eq!(Some("3000".to_string()), port_row(&model).value);
            }
        }

        mod cursor {
            use super::*;

            #[test]
            fn left_and_right_move_the_cursor() {
                let mut model = editing_port("abcd");

                model.update(Action::Left);
                model.update(Action::Left);
                assert_eq!(&editing_at("abcd", 2), model.mode());

                model.update(Action::Right);
                assert_eq!(&editing_at("abcd", 3), model.mode());
            }

            #[test]
            fn left_at_the_start_and_right_at_the_end_keep_the_cursor() {
                let mut model = editing_port("ab");

                model.update(Action::Right);
                assert_eq!(&editing_at("ab", 2), model.mode());

                model.update(Action::Home);
                model.update(Action::Left);
                assert_eq!(&editing_at("ab", 0), model.mode());
            }

            #[test]
            fn home_and_end_move_the_cursor_to_the_bounds() {
                let mut model = editing_port("abcd");

                model.update(Action::Home);
                assert_eq!(&editing_at("abcd", 0), model.mode());

                model.update(Action::End);
                assert_eq!(&editing_at("abcd", 4), model.mode());
            }

            #[test]
            fn input_inserts_at_the_cursor() {
                let mut model = editing_port("abcd");
                model.update(Action::Left);
                model.update(Action::Left);

                model.update(Action::Input('X'));

                assert_eq!(&editing_at("abXcd", 3), model.mode());
            }

            #[test]
            fn backspace_removes_the_character_before_the_cursor() {
                let mut model = editing_port("abcd");
                model.update(Action::Left);

                model.update(Action::Backspace);

                assert_eq!(&editing_at("abd", 2), model.mode());
            }

            #[test]
            fn backspace_at_the_start_does_nothing() {
                let mut model = editing_port("ab");
                model.update(Action::Home);

                model.update(Action::Backspace);

                assert_eq!(&editing_at("ab", 0), model.mode());
            }

            #[test]
            fn delete_removes_the_character_under_the_cursor() {
                let mut model = editing_port("abcd");
                model.update(Action::Home);

                model.update(Action::Delete);

                assert_eq!(&editing_at("bcd", 0), model.mode());
            }

            #[test]
            fn delete_at_the_end_does_nothing() {
                let mut model = editing_port("ab");

                model.update(Action::Delete);

                assert_eq!(&editing_at("ab", 2), model.mode());
            }

            #[test]
            fn multibyte_characters_count_as_one_cursor_step() {
                let mut model = editing_port("aéb");
                model.update(Action::Left);

                model.update(Action::Backspace);
                model.update(Action::Input('è'));

                assert_eq!(&editing_at("aèb", 2), model.mode());
            }
        }
    }

    mod ending {
        use super::*;

        fn model() -> ReviewModel {
            let mut store = Store::default();
            store.set("a", "value", Origin::Discovered);

            ReviewModel::new(vec![spec("a", "A")], store, vec![])
        }

        #[test]
        fn confirm_returns_the_reviewed_store() {
            let mut model = model();
            model.update(Action::Edit);
            model.update(Action::Input('!'));
            model.update(Action::Save);
            model.update(Action::FocusContinue);

            let outcome = model.update(Action::Confirm);

            let mut expected_store = Store::default();
            expected_store.set("a", "value!", Origin::User);
            assert_eq!(Some(ReviewOutcome::Confirmed(expected_store)), outcome);
        }

        #[test]
        fn confirm_with_errors_opens_the_errors_popup_instead_of_ending() {
            let mut store = Store::default();
            store.set("a", "value", Origin::Discovered);
            let errors = vec![
                FieldError::new("b", "B is required"),
                FieldError::new("c", "C is required"),
            ];
            let mut model = ReviewModel::new(
                vec![spec("a", "A"), spec("b", "B"), spec("c", "C")],
                store,
                errors,
            );
            model.update(Action::FocusContinue);

            let outcome = model.update(Action::Confirm);

            assert_eq!(None, outcome);
            assert_eq!(&Mode::ErrorsPopup { selected: 0 }, model.mode());
        }

        #[test]
        fn confirm_is_ignored_while_navigating() {
            let outcome = model().update(Action::Confirm);

            assert_eq!(None, outcome);
        }

        #[test]
        fn confirm_is_ignored_while_editing() {
            let mut model = model();
            model.update(Action::Edit);

            let outcome = model.update(Action::Confirm);

            assert_eq!(None, outcome);
        }

        #[test]
        fn abort_returns_aborted_while_navigating() {
            let outcome = model().update(Action::Abort);

            assert_eq!(Some(ReviewOutcome::Aborted), outcome);
        }

        #[test]
        fn abort_returns_aborted_while_editing() {
            let mut model = model();
            model.update(Action::Edit);

            let outcome = model.update(Action::Abort);

            assert_eq!(Some(ReviewOutcome::Aborted), outcome);
        }

        #[test]
        fn abort_returns_aborted_on_a_button() {
            let mut model = model();
            model.update(Action::FocusAbort);

            let outcome = model.update(Action::Abort);

            assert_eq!(Some(ReviewOutcome::Aborted), outcome);
        }
    }

    mod notice_popup {
        use super::*;

        fn model_with_notice() -> ReviewModel {
            ReviewModel::new(
                vec![spec("a", "A"), spec("b", "B")],
                Store::default(),
                vec![],
            )
            .with_notice("No running Cardano node found")
        }

        #[test]
        fn starts_with_the_notice_popup_opened_on_the_given_message() {
            assert_eq!(
                &Mode::NoticePopup {
                    message: "No running Cardano node found".to_string()
                },
                model_with_notice().mode()
            );
        }

        #[test]
        fn close_popup_closes_the_notice_and_goes_back_to_the_table() {
            let mut model = model_with_notice();

            let outcome = model.update(Action::ClosePopup);

            assert_eq!(None, outcome);
            assert_eq!(&Mode::Navigating, model.mode());
            assert_eq!(0, model.selected());
        }

        #[test]
        fn other_actions_keep_the_notice_opened() {
            let mut model = model_with_notice();

            for action in [Action::Down, Action::Edit, Action::FocusContinue] {
                let outcome = model.update(action.clone());

                assert_eq!(None, outcome, "for {action:?}");
                assert!(
                    matches!(model.mode(), Mode::NoticePopup { .. }),
                    "for {action:?}, got {:?}",
                    model.mode()
                );
            }
            assert_eq!(0, model.selected());
        }

        #[test]
        fn abort_ends_the_review_from_the_notice() {
            let mut model = model_with_notice();

            assert_eq!(Some(ReviewOutcome::Aborted), model.update(Action::Abort));
        }
    }

    mod guess_keys {
        use crate::store::Entry;

        use super::*;

        fn model_guessing_from_network() -> ReviewModel {
            let mut store = Store::default();
            store.set("network", "preview", Origin::Discovered);
            store.set("other", "value", Origin::Discovered);
            let errors = vec![FieldError::new("aggregator", "Aggregator is required")];

            ReviewModel::new(
                vec![
                    spec("network", "Network"),
                    spec("other", "Other"),
                    spec("aggregator", "Aggregator"),
                ],
                store,
                errors,
            )
            .with_guess_keys(&["network"])
        }

        /// Replace the value of the selected row with the given one, as a user would: erase the
        /// current value, type the new one, then save it
        fn replace(model: &mut ReviewModel, value: &str) -> Option<ReviewOutcome> {
            model.update(Action::Edit);
            let Mode::Editing { buffer, .. } = model.mode() else {
                panic!("Expected the selected row to be edited");
            };
            for _ in 0..buffer.chars().count() {
                model.update(Action::Backspace);
            }
            for character in value.chars() {
                model.update(Action::Input(character));
            }
            model.update(Action::Save)
        }

        fn entry(value: &str, origin: Origin) -> Entry {
            Entry {
                value: value.to_string(),
                origin,
            }
        }

        #[test]
        fn saving_a_changed_guess_key_value_ends_the_review_as_edited_despite_errors() {
            let mut model = model_guessing_from_network();

            let outcome = replace(&mut model, "preprod");

            let Some(ReviewOutcome::Edited(store)) = outcome else {
                panic!("Expected Some(Edited), got {outcome:?}");
            };
            assert_eq!(
                Some(entry("preprod", Origin::User)),
                store.get("network").cloned()
            );
        }

        #[test]
        fn saving_a_changed_guess_key_value_demotes_the_user_values_of_the_other_guess_keys() {
            let mut store = Store::default();
            store.set("network", "preview", Origin::Discovered);
            store.set("magic", "2", Origin::User);
            store.set("other_guess", "value", Origin::Discovered);
            store.set("other", "value", Origin::User);
            let mut model = ReviewModel::new(
                vec![
                    spec("network", "Network"),
                    spec("magic", "Magic"),
                    spec("other_guess", "Other guess"),
                    spec("other", "Other"),
                ],
                store,
                vec![],
            )
            .with_guess_keys(&["network", "magic", "other_guess"]);

            let outcome = replace(&mut model, "preprod");

            let Some(ReviewOutcome::Edited(store)) = outcome else {
                panic!("Expected Some(Edited), got {outcome:?}");
            };
            let entry_of = |key| store.get(key).cloned().unwrap();
            assert_eq!(
                (
                    entry("preprod", Origin::User),
                    entry("2", Origin::Guessed),
                    entry("value", Origin::Discovered),
                    entry("value", Origin::User),
                ),
                (
                    entry_of("network"),
                    entry_of("magic"),
                    entry_of("other_guess"),
                    entry_of("other"),
                )
            );
        }

        #[test]
        fn saving_an_unchanged_guess_key_value_keeps_reviewing() {
            let mut model = model_guessing_from_network();

            let outcome = replace(&mut model, "preview");

            assert_eq!(None, outcome);
            assert_eq!(&Mode::Navigating, model.mode());
        }

        #[test]
        fn saving_another_value_keeps_reviewing() {
            let mut model = model_guessing_from_network();
            model.update(Action::Down);

            let outcome = replace(&mut model, "new value");

            assert_eq!(None, outcome);
        }

        #[test]
        fn starts_on_the_given_row() {
            let model = model_guessing_from_network().with_selected(1);

            assert_eq!(1, model.selected());
        }

        #[test]
        fn starts_on_the_last_row_when_the_given_one_is_out_of_the_table() {
            let model = model_guessing_from_network().with_selected(10);

            assert_eq!(2, model.selected());
        }
    }
}
