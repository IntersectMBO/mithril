//! Pure mapping of the keyboard events to the result screen actions

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui::setup_result::model::Action;

/// Map a key event to the action it triggers, if any
pub fn to_action(key: KeyEvent) -> Option<Action> {
    match (key.modifiers, key.code) {
        (KeyModifiers::NONE, KeyCode::Enter | KeyCode::Esc) => Some(Action::Exit),
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => Some(Action::Exit),

        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_esc_and_ctrl_c_exit() {
        for key in [
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            assert_eq!(Some(Action::Exit), to_action(key), "{key:?}");
        }
    }

    #[test]
    fn other_keys_are_ignored() {
        for key in [
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT),
        ] {
            assert_eq!(None, to_action(key), "{key:?}");
        }
    }
}
