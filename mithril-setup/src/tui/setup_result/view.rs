//! Rendering of the result screen

use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};

use crate::runner::SetupResult;
use crate::tui::setup_result::model::COMMAND_INTRO;
use crate::tui::widgets::{ButtonWidget, WrappedText};

const HELP: &[&str] = &["Enter/Esc exit"];

/// Title of the box
const TITLE: &str = " Setup result ";
/// Mark in front of the message, telling the setup succeeded
const SUCCESS_MARK: &str = "✓";

// Layout sizes are counted in terminal cells: rows for heights, characters for widths
/// Minimum height of the content, it takes all the remaining rows
const CONTENT_MIN_HEIGHT: u16 = 3;
/// Height of the button line
const BUTTON_HEIGHT: u16 = 1;
/// Height of the footer top and bottom borders, the height of its lines is added to it
const FOOTER_BORDERS_HEIGHT: u16 = 2;

/// Draw the result of the setup, its exit button and the keys help in the frame
pub fn render(setup_result: &SetupResult, frame: &mut Frame) {
    // The footer takes the full width, its help goes on more lines when it doesn't fit
    let footer_block = Block::bordered();
    let help_lines =
        WrappedText::key_help(HELP).lines(footer_block.inner(frame.area()).width.into());
    let footer_height = FOOTER_BORDERS_HEIGHT + help_lines.len() as u16;

    let [content_area, button_area, footer_area] = Layout::vertical([
        Constraint::Min(CONTENT_MIN_HEIGHT),
        Constraint::Length(BUTTON_HEIGHT),
        Constraint::Length(footer_height),
    ])
    .areas(frame.area());

    let content_block = Block::bordered().title(TITLE);
    let text_area = content_block.inner(content_area);
    let text_width = usize::from(text_area.width);
    let wrapped =
        |text: &str| WrappedText::words(text).lines(text_width).into_iter().map(Line::from);
    let text_lines: Vec<Line> = wrapped(&format!("{SUCCESS_MARK} {}", setup_result.message))
        .map(|line| line.green())
        .chain([Line::default()])
        .chain(wrapped(COMMAND_INTRO))
        .chain(wrapped(setup_result.command).map(|line| line.bold()))
        .chain([Line::default()])
        .chain(setup_result.additional_info.into_iter().flat_map(wrapped))
        .collect();

    // The text is centered in the box, each line horizontally and all the lines vertically
    let [centered_text_area] = Layout::vertical([Constraint::Length(text_lines.len() as u16)])
        .flex(Flex::Center)
        .areas(text_area);
    frame.render_widget(content_block, content_area);
    frame.render_widget(Paragraph::new(text_lines).centered(), centered_text_area);

    // The only button of the screen, it always has the focus
    let exit_button = ButtonWidget {
        label: "Exit",
        focused: true,
    };
    let [exit_area] = Layout::horizontal([Constraint::Length(exit_button.width())])
        .flex(Flex::Center)
        .areas(button_area);
    frame.render_widget(exit_button, exit_area);

    let footer_lines: Vec<Line> =
        help_lines.into_iter().map(|line| Line::from(line).dim()).collect();
    frame.render_widget(
        Paragraph::new(footer_lines).block(footer_block),
        footer_area,
    );
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    use super::*;

    const COMMAND: &str = "./mithril-signer-setup.sh install";

    fn setup_result() -> SetupResult {
        SetupResult {
            message: "The setup script is generated",
            command: COMMAND,
            additional_info: Some("Additional information"),
        }
    }

    fn rendered_buffer(setup_result: &SetupResult, width: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, 14)).unwrap();
        terminal.draw(|frame| render(setup_result, frame)).unwrap();

        terminal.backend().buffer().clone()
    }

    fn lines(buffer: &Buffer) -> Vec<String> {
        buffer
            .content()
            .chunks(buffer.area.width as usize)
            .map(|line| line.iter().map(|cell| cell.symbol()).collect())
            .collect()
    }

    #[test]
    fn shows_the_message_the_command_the_button_and_the_help() {
        let text = lines(&rendered_buffer(&setup_result(), 100)).join("\n");

        for expected in [
            "✓ The setup script is generated",
            COMMAND_INTRO,
            "./mithril-signer-setup.sh install",
            "[ Exit ]",
            "Enter/Esc exit",
        ] {
            assert!(
                text.contains(expected),
                "'{expected}' not found in:\n{text}"
            );
        }
    }

    #[test]
    fn command_goes_on_more_lines_on_a_narrow_terminal() {
        // Longer than the 38 characters inside the borders of a 40 characters wide terminal
        const LONG_COMMAND: &str =
            "sudo this-is-a-very-long-command-line && this-is-secondary-very-long-command";
        let setup_result = SetupResult {
            command: LONG_COMMAND,
            ..setup_result()
        };

        let text = lines(&rendered_buffer(&setup_result, 40)).join("\n");

        assert!(!text.contains(LONG_COMMAND), "{text}");
        assert!(
            text.contains("sudo this-is-a-very-long-command-line"),
            "{text}"
        );
        assert!(
            text.contains("&& this-is-secondary-very-long-command"),
            "{text}"
        );
    }
}
