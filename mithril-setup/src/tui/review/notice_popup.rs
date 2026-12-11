//! Popup telling the user a message when the review starts, ie: why the discovery failed

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph, Widget};

use crate::tui::widgets::WrappedText;

/// Title of the popup
const TITLE: &str = " Warning ";
/// What the user does once the popup is closed
const HINT: &str = "Your node's settings could not be detected. You can still enter them yourself in the table to continue the setup.";
/// Width of the popup, in percent of the area it is drawn over
const WIDTH_PERCENT: u16 = 80;
/// Height of the popup top and bottom borders
const BORDERS_HEIGHT: u16 = 2;
/// Width of the popup left and right borders
const BORDERS_WIDTH: u16 = 2;

/// Popup telling a message, then how to go on, centered over the area it is drawn in
pub struct NoticePopup<'a> {
    /// Message told to the user
    pub message: &'a str,
}

impl NoticePopup<'_> {
    /// The message, an empty line, then the hint, going on more lines when they don't fit
    fn lines(&self, width: usize) -> Vec<Line<'static>> {
        let message = WrappedText::words(self.message).lines(width);
        let hint = WrappedText::words(HINT).lines(width);

        message
            .into_iter()
            .chain([String::new()])
            .chain(hint)
            .map(Line::from)
            .collect()
    }
}

impl Widget for NoticePopup<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let [popup_area] = Layout::horizontal([Constraint::Percentage(WIDTH_PERCENT)])
            .flex(Flex::Center)
            .areas(area);
        let text_width = popup_area.width.saturating_sub(BORDERS_WIDTH);

        let lines = self.lines(text_width.into());
        let height = BORDERS_HEIGHT + lines.len() as u16;
        let [popup_area] = Layout::vertical([Constraint::Length(height)])
            .flex(Flex::Center)
            .areas(popup_area);

        let paragraph = Paragraph::new(lines)
            .block(Block::bordered().title(TITLE).border_style(Style::new().yellow()));

        // The table under the popup is cleared first, so it doesn't show through
        Clear.render(popup_area, buf);
        paragraph.render(popup_area, buf);
    }
}
