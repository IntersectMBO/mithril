//! Terminal shell running the TUI screens: owns the terminal and reads the keyboard, paste and
//! mouse events

use std::io::{self, stdout};

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind,
};
use ratatui::crossterm::execute;

use crate::runner::{ReviewOutcome, SetupResult};
use crate::schema::{FieldError, FieldSpec};
use crate::store::Store;
use crate::tui::review::keys::{mouse_to_action, paste_to_action, to_action};
use crate::tui::review::model::ReviewModel;
use crate::tui::review::view::render;
use crate::tui::setup_result::model::Action as ResultAction;
use crate::tui::setup_result::{keys as result_keys, view as result_view};

/// Let the user review the store values described by the specs in a table (blocking)
pub fn review(
    specs: Vec<FieldSpec>,
    store: Store,
    errors: Vec<FieldError>,
) -> io::Result<ReviewOutcome> {
    let mut terminal = ratatui::try_init()?;
    let result = TerminalModesGuard::enable().and_then(|_terminal_modes| {
        run_review(&mut terminal, ReviewModel::new(specs, store, errors))
    });
    ratatui::restore();

    result
}

fn run_review(terminal: &mut DefaultTerminal, mut model: ReviewModel) -> io::Result<ReviewOutcome> {
    loop {
        terminal.draw(|frame| render(&model, frame))?;

        let action = match event::read()? {
            // Only key presses: some platforms (e.g. Windows) also send key releases
            Event::Key(key) if key.kind == KeyEventKind::Press => to_action(key, model.mode()),
            Event::Paste(text) => paste_to_action(text, model.mode()),
            Event::Mouse(mouse) => mouse_to_action(mouse, model.mode()),
            _ => None,
        };

        if let Some(action) = action
            && let Some(outcome) = model.update(action)
        {
            return Ok(outcome);
        }
    }
}

/// Show the result of the setup until the user exits, then print it in the terminal (blocking)
///
/// The mouse is not captured, so the command can be selected to be copied.
pub fn show_result(setup_result: SetupResult) -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    let result = run_result(&mut terminal, &setup_result);
    ratatui::restore();
    result?;

    // The screen is cleared on exit: the printed result stays in the terminal
    println!("{}", setup_result.text_printed_on_exit());

    Ok(())
}

fn run_result(terminal: &mut DefaultTerminal, setup_result: &SetupResult) -> io::Result<()> {
    loop {
        terminal.draw(|frame| result_view::render(setup_result, frame))?;

        // Only key presses: some platforms (e.g. Windows) also send key releases
        if let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && result_keys::to_action(key) == Some(ResultAction::Exit)
        {
            return Ok(());
        }
    }
}

/// Terminal modes enabled while this guard is alive: mouse capture and bracketed paste
///
/// Without the mouse capture, terminals turn each wheel step into several arrow key presses.
/// Without the bracketed paste, a pasted text arrives as typed keys, its newlines as `Enter`.
/// The modes are disabled on drop, also on a panic: the ratatui panic hook does not disable them,
/// which would leave the terminal printing escape sequences on each mouse move or paste.
struct TerminalModesGuard;

impl TerminalModesGuard {
    fn enable() -> io::Result<Self> {
        // Created first, so the modes are disabled when dropped if enabling one of them fails
        let modes = Self;
        execute!(stdout(), EnableMouseCapture)?;
        // Not supported by every terminal (e.g. legacy Windows consoles), a paste then arrives
        // as typed keys
        let _ = execute!(stdout(), EnableBracketedPaste);

        Ok(modes)
    }
}

impl Drop for TerminalModesGuard {
    fn drop(&mut self) {
        // Nothing else can be done if it fails while dropping
        let _ = execute!(stdout(), DisableBracketedPaste);
        let _ = execute!(stdout(), DisableMouseCapture);
    }
}
