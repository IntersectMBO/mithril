//! Rendering of the review table

use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::symbols::scrollbar;
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Cell, HighlightSpacing, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Table, TableState,
};

use crate::tui::review::columns::{COLUMN_SPACING, COLUMNS, HIGHLIGHT_SYMBOL, ValueColumn};
use crate::tui::review::errors_popup::ErrorsPopup;
use crate::tui::review::model::{Button, Mode, ReviewModel, Status};
use crate::tui::review::notice_popup::NoticePopup;
use crate::tui::widgets::{ButtonWidget, WrappedText};

const NAVIGATING_HELP: &[&str] = &[
    "↑/↓ move",
    "Enter edit",
    "Ctrl+S go to Continue",
    "Esc go to Abort",
    "Ctrl+C abort",
];
const EDITING_HELP: &[&str] = &["Enter save", "Esc cancel", "Ctrl+C abort"];
const BUTTONS_HELP: &[&str] = &["←/→ choose", "↑ back to the table", "Enter press", "Ctrl+C abort"];
const ERRORS_POPUP_HELP: &[&str] =
    &["↑/↓ choose", "Enter go to the field", "Esc close", "Ctrl+C abort"];
const NOTICE_POPUP_HELP: &[&str] = &["Enter/Esc close", "Ctrl+C abort"];

const ABORT_DESCRIPTION: &str = "Quit the setup without saving the values";
const CONTINUE_DESCRIPTION: &str = "Check the values and go to the next step";

// Layout sizes are counted in terminal cells: rows for heights, characters for widths
/// Minimum height of the table, it takes all the remaining rows
const TABLE_MIN_HEIGHT: u16 = 3;
/// Height of the table header line
const TABLE_HEADER_HEIGHT: u16 = 1;
/// Height of the buttons line
const BUTTONS_HEIGHT: u16 = 1;
/// Space between two buttons
const BUTTONS_SPACING: u16 = 3;
/// Height of the footer top and bottom borders, the height of its lines is added to it
const FOOTER_BORDERS_HEIGHT: u16 = 2;

/// Draw the review table, its buttons and its footer in the frame
pub fn render(model: &ReviewModel, frame: &mut Frame) {
    // The footer takes the full width, its texts go on more lines when they don't fit
    let footer_block = Block::bordered();
    let footer_lines = footer_lines(model, footer_block.inner(frame.area()).width.into());
    let footer_height = FOOTER_BORDERS_HEIGHT + footer_lines.len() as u16;

    let [table_area, buttons_area, footer_area] = Layout::vertical([
        Constraint::Min(TABLE_MIN_HEIGHT),
        Constraint::Length(BUTTONS_HEIGHT),
        Constraint::Length(footer_height),
    ])
    .areas(frame.area());

    render_table(model, frame, table_area);
    render_buttons(model, frame, buttons_area);
    frame.render_widget(
        Paragraph::new(footer_lines).block(footer_block),
        footer_area,
    );

    // Drawn last, over the table
    if let Mode::ErrorsPopup { selected } = model.mode() {
        let model_rows = model.rows();
        let popup = ErrorsPopup {
            rows: model
                .rows_in_error()
                .iter()
                .filter_map(|index| model_rows.get(*index))
                .collect(),
            selected: *selected,
        };
        frame.render_widget(popup, table_area);
    }
    if let Mode::NoticePopup { message } = model.mode() {
        frame.render_widget(NoticePopup { message }, table_area);
    }
}

/// Lines of the footer in the given width: the description and the errors of the described row,
/// then the keys help
fn footer_lines(model: &ReviewModel, width: usize) -> Vec<Line<'static>> {
    let model_rows = model.rows();
    let rows_in_error = model.rows_in_error();

    // Row described in the footer: the selected one, or the one chosen in the errors popup
    let described_row = match model.mode() {
        Mode::Navigating | Mode::Editing { .. } => model_rows.get(model.selected()),
        Mode::ErrorsPopup { selected } => {
            rows_in_error.get(*selected).and_then(|index| model_rows.get(*index))
        }
        Mode::OnButton(_) | Mode::NoticePopup { .. } => None,
    };
    let (description, errors) = match (model.mode(), described_row) {
        (Mode::OnButton(Button::Abort), _) => (ABORT_DESCRIPTION, String::new()),
        (Mode::OnButton(Button::Continue), _) => (CONTINUE_DESCRIPTION, String::new()),
        (_, Some(row)) => {
            let errors = match row.errors.as_slice() {
                [] => String::new(),
                [error] => format!("Error: {error}"),
                errors => format!("Errors: {}", errors.join("; ")),
            };
            (row.description, errors)
        }
        (_, None) => ("", String::new()),
    };
    let help = match model.mode() {
        Mode::Navigating => NAVIGATING_HELP,
        Mode::Editing { .. } => EDITING_HELP,
        Mode::OnButton(_) => BUTTONS_HELP,
        Mode::ErrorsPopup { .. } => ERRORS_POPUP_HELP,
        Mode::NoticePopup { .. } => NOTICE_POPUP_HELP,
    };

    // An empty errors text still takes a line, so the help lines don't move between rows
    let description_lines = WrappedText::words(description).lines(width);
    let errors_lines = WrappedText::words(&errors).lines(width);
    let help_lines = WrappedText::key_help(help).lines(width);
    description_lines
        .into_iter()
        .map(Line::from)
        .chain(errors_lines.into_iter().map(|line| Line::from(line).red()))
        .chain(help_lines.into_iter().map(|line| Line::from(line).dim()))
        .collect()
}

/// Draw the table of the values in the area, with the selected row highlighted
fn render_table(model: &ReviewModel, frame: &mut Frame, area: Rect) {
    let model_rows = model.rows();
    let selected_position = format!(" {}/{} ", model.selected() + 1, model_rows.len());
    let table_block = Block::bordered()
        .title(" Review ")
        .title_bottom(Line::from(selected_position).left_aligned());
    let value_column = ValueColumn::in_table(table_block.inner(area));

    let table_rows = model_rows.iter().enumerate().map(|(index, row)| {
        let value = match model.mode() {
            Mode::Editing { buffer, cursor } if index == model.selected() => {
                value_column.edited_value(buffer, *cursor)
            }
            _ => value_column.value(row.value.as_deref().unwrap_or_default()),
        };
        let origin = row.origin.map(|origin| format!("{origin:?}")).unwrap_or_default();
        let status = match row.status() {
            Status::Ok => Span::raw("OK").green(),
            Status::NotSet => Span::raw("Not set").dim(),
            Status::Missing => Span::raw("Missing").red(),
            Status::Invalid => Span::raw("Invalid").red(),
        };

        Row::new(vec![
            Cell::from(row.label),
            Cell::from(value),
            Cell::from(origin),
            Cell::from(status),
        ])
    });

    let table = Table::new(table_rows, COLUMNS)
        .header(
            Row::new(vec!["Label", "Value", "Origin", "Status"])
                .height(TABLE_HEADER_HEIGHT)
                .bold(),
        )
        .block(table_block)
        .column_spacing(COLUMN_SPACING)
        // While editing the row is bold, so the reversed cursor stands out
        .row_highlight_style(match model.mode() {
            Mode::Editing { .. } => Style::new().bold(),
            Mode::Navigating
            | Mode::OnButton(_)
            | Mode::ErrorsPopup { .. }
            | Mode::NoticePopup { .. } => Style::new().reversed(),
        })
        .highlight_symbol(HIGHLIGHT_SYMBOL)
        // Keep the space of the highlight symbol when no row is selected, so the columns don't move
        .highlight_spacing(HighlightSpacing::Always);

    // No row is selected while a button or the popup has the focus, so only one element is
    // highlighted
    let selected_row = match model.mode() {
        Mode::OnButton(_) | Mode::ErrorsPopup { .. } | Mode::NoticePopup { .. } => None,
        Mode::Navigating | Mode::Editing { .. } => Some(model.selected()),
    };
    let mut table_state = TableState::default().with_selected(selected_row);
    frame.render_stateful_widget(table, area, &mut table_state);
    render_scrollbar(frame, area, model_rows.len(), table_state.offset());
}

/// Draw a scrollbar over the right border of the table, only when some rows are hidden
///
/// The thumb follows the first shown row (the `offset` of the table).
fn render_scrollbar(frame: &mut Frame, table_area: Rect, rows_count: usize, offset: usize) {
    // Lines of the rows: inside the top and bottom borders, below the header
    let inside_borders = table_area.inner(Margin::new(0, 1));
    let [_, rows_area] =
        Layout::vertical([Constraint::Length(TABLE_HEADER_HEIGHT), Constraint::Fill(1)])
            .areas(inside_borders);

    let visible_rows = usize::from(rows_area.height);
    if rows_count <= visible_rows {
        return;
    }

    // The thumb is as long as the track minus the hidden rows, so it moves one cell on each scroll
    let hidden_rows = rows_count - visible_rows;
    let mut scrollbar_state = ScrollbarState::new(hidden_rows + 1)
        .viewport_content_length(visible_rows.saturating_sub(hidden_rows).max(1))
        .position(offset);
    let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .symbols(scrollbar::VERTICAL)
        .begin_symbol(None)
        .end_symbol(None);
    frame.render_stateful_widget(scrollbar, rows_area, &mut scrollbar_state);
}

/// Draw the `Abort` and `Continue` buttons centered in the area, with the focused one highlighted
fn render_buttons(model: &ReviewModel, frame: &mut Frame, area: Rect) {
    let focused_button = match model.mode() {
        Mode::OnButton(button) => Some(*button),
        Mode::Navigating
        | Mode::Editing { .. }
        | Mode::ErrorsPopup { .. }
        | Mode::NoticePopup { .. } => None,
    };
    let abort_button = ButtonWidget {
        label: "Abort",
        focused: focused_button == Some(Button::Abort),
    };
    let continue_button = ButtonWidget {
        label: "Continue",
        focused: focused_button == Some(Button::Continue),
    };
    // Buttons take their own width and are centered in the line
    let [abort_area, continue_area] = Layout::horizontal([
        Constraint::Length(abort_button.width()),
        Constraint::Length(continue_button.width()),
    ])
    .flex(Flex::Center)
    .spacing(BUTTONS_SPACING)
    .areas(area);
    frame.render_widget(abort_button, abort_area);
    frame.render_widget(continue_button, continue_area);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::Modifier;

    use crate::schema::{FieldError, FieldSpec, Presence};
    use crate::store::{Origin, Store};
    use crate::tui::review::columns::VALUE_MAX_WIDTH;
    use crate::tui::review::model::Action;
    use crate::tui::widgets::KEY_HELP_SEPARATOR;

    use super::*;

    fn model() -> ReviewModel {
        model_with_socket("/ipc/node.socket")
    }

    fn model_with_socket(socket: &str) -> ReviewModel {
        let specs = vec![
            FieldSpec {
                key: "socket",
                label: "Socket path",
                description: "Path of the node socket",
                presence: Presence::Required,
                rules: vec![],
                default: None,
            },
            FieldSpec {
                key: "network",
                label: "Network",
                description: "Name of the network",
                presence: Presence::Required,
                rules: vec![],
                default: None,
            },
        ];
        let mut store = Store::default();
        store.set("socket", socket, Origin::Discovered);
        let errors = vec![FieldError::new("network", "Network is required")];

        ReviewModel::new(specs, store, errors)
    }

    fn rendered_buffer(model: &ReviewModel) -> Buffer {
        rendered_buffer_with_size(model, 100, 12)
    }

    fn rendered_buffer_with_size(model: &ReviewModel, width: u16, height: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(model, frame)).unwrap();

        terminal.backend().buffer().clone()
    }

    fn lines(buffer: &Buffer) -> Vec<String> {
        buffer
            .content()
            .chunks(buffer.area.width as usize)
            .map(|line| line.iter().map(|cell| cell.symbol()).collect())
            .collect()
    }

    /// Render the model and return the drawn text, one line per terminal row
    fn rendered_text(model: &ReviewModel) -> String {
        lines(&rendered_buffer(model)).join("\n")
    }

    /// Render the model and return the drawn text of the footer only
    fn rendered_footer(model: &ReviewModel) -> String {
        let lines = lines(&rendered_buffer(model));
        // The description, errors and help fit on one line each in the default test terminal
        let footer_height = FOOTER_BORDERS_HEIGHT as usize + 3;

        lines[lines.len() - footer_height..].join("\n")
    }

    /// The help with all its items on one line
    fn one_line(help: &[&str]) -> String {
        help.join(KEY_HELP_SEPARATOR)
    }

    /// Modifiers of the cell at `offset` characters after the start of `text`
    fn modifier_at(buffer: &Buffer, text: &str, offset: usize) -> Modifier {
        let (y, x) = lines(buffer)
            .iter()
            .enumerate()
            .find_map(|(y, line)| {
                line.find(text)
                    .map(|byte_index| (y, line[..byte_index].chars().count()))
            })
            .unwrap_or_else(|| panic!("'{text}' not found in:\n{}", lines(buffer).join("\n")));

        buffer[((x + offset) as u16, y as u16)].modifier
    }

    /// Whether the cell at `offset` characters after the start of `text` is drawn reversed
    fn is_reversed(buffer: &Buffer, text: &str, offset: usize) -> bool {
        modifier_at(buffer, text, offset).contains(Modifier::REVERSED)
    }

    #[test]
    fn shows_the_columns_headers() {
        let text = rendered_text(&model());

        for header in ["Label", "Value", "Origin", "Status"] {
            assert!(text.contains(header), "'{header}' not found in:\n{text}");
        }
    }

    #[test]
    fn shows_each_row_label_value_origin_and_status() {
        let text = rendered_text(&model());

        for expected in [
            "Socket path",
            "/ipc/node.socket",
            "Discovered",
            "OK",
            "Network",
            "Missing",
        ] {
            assert!(
                text.contains(expected),
                "'{expected}' not found in:\n{text}"
            );
        }
    }

    #[test]
    fn shows_the_description_of_the_selected_row_only() {
        let mut model = model();
        model.update(Action::Down);

        let text = rendered_text(&model);

        assert!(text.contains("Name of the network"), "{text}");
        assert!(!text.contains("Path of the node socket"), "{text}");
    }

    #[test]
    fn footer_shows_the_errors_of_the_selected_row_only() {
        let mut model = model();

        let footer = rendered_footer(&model);
        assert!(!footer.contains("Network is required"), "{footer}");

        model.update(Action::Down);

        let footer = rendered_footer(&model);
        assert!(footer.contains("Error: Network is required"), "{footer}");
    }

    #[test]
    fn footer_prefixes_several_errors_with_errors() {
        let specs = vec![FieldSpec {
            key: "network",
            label: "Network",
            description: "Name of the network",
            presence: Presence::Optional,
            rules: vec![],
            default: None,
        }];
        let errors = vec![
            FieldError::new("network", "first"),
            FieldError::new("network", "second"),
        ];
        let model = ReviewModel::new(specs, Store::default(), errors);

        let footer = rendered_footer(&model);

        assert!(footer.contains("Errors: first; second"), "{footer}");
    }

    #[test]
    fn unset_optional_value_shows_not_set_dimmed() {
        let specs = vec![FieldSpec {
            key: "magic",
            label: "Network magic",
            description: "Magic number of the network",
            presence: Presence::Optional,
            rules: vec![],
            default: None,
        }];
        let model = ReviewModel::new(specs, Store::default(), vec![]);

        let buffer = rendered_buffer(&model);

        let text = lines(&buffer).join("\n");
        assert!(!text.contains("OK"), "{text}");
        assert!(modifier_at(&buffer, "Not set", 0).contains(Modifier::DIM));
    }

    #[test]
    fn shows_the_navigating_keys_help() {
        let text = rendered_text(&model());

        assert!(text.contains(&one_line(NAVIGATING_HELP)), "{text}");
        assert!(!text.contains(&one_line(EDITING_HELP)), "{text}");
    }

    #[test]
    fn shows_the_editing_keys_help() {
        let mut model = model();
        model.update(Action::Edit);

        let text = rendered_text(&model);

        assert!(text.contains(&one_line(EDITING_HELP)), "{text}");
        assert!(!text.contains(&one_line(NAVIGATING_HELP)), "{text}");
    }

    #[test]
    fn selected_row_is_reversed_while_navigating() {
        let buffer = rendered_buffer(&model());

        assert!(is_reversed(&buffer, "/ipc/node.socket", 0));
    }

    #[test]
    fn only_the_character_under_the_cursor_is_reversed_while_editing() {
        let mut model = model();
        model.update(Action::Edit);
        model.update(Action::Left);
        model.update(Action::Left);

        let buffer = rendered_buffer(&model);

        // "/ipc/node.socket": the cursor is on the 'e' (offset 14)
        assert!(!is_reversed(&buffer, "/ipc/node.socket", 13));
        assert!(is_reversed(&buffer, "/ipc/node.socket", 14));
        assert!(!is_reversed(&buffer, "/ipc/node.socket", 15));
    }

    #[test]
    fn cursor_at_the_end_add_an_empty_reversed_cell_after_the_value() {
        let mut model = model();
        model.update(Action::Edit);

        let buffer = rendered_buffer(&model);

        assert!(!is_reversed(&buffer, "/ipc/node.socket", 15));
        assert!(is_reversed(&buffer, "/ipc/node.socket", 16));
    }

    mod narrow_terminal {
        use super::*;

        #[test]
        fn help_goes_on_more_lines_on_a_narrow_terminal() {
            let buffer = rendered_buffer_with_size(&model(), 60, 12);
            let text = lines(&buffer).join("\n");

            assert!(!text.contains(&one_line(NAVIGATING_HELP)), "{text}");
            for item in NAVIGATING_HELP {
                assert!(text.contains(item), "'{item}' not found in:\n{text}");
            }
        }

        #[test]
        fn error_goes_on_more_lines_on_a_narrow_terminal() {
            let mut model = model();
            model.update(Action::Down);

            let buffer = rendered_buffer_with_size(&model, 24, 20);
            let text = lines(&buffer).join("\n");

            assert!(!text.contains("Error: Network is required"), "{text}");
            assert!(text.contains("Error: Network is"), "{text}");
            assert!(text.contains("required"), "{text}");
        }
    }

    mod long_values {
        use super::*;

        /// Socket path longer than the value column
        fn long_socket() -> String {
            format!("/ipc/{}/node.socket", "x".repeat(80))
        }

        #[test]
        fn value_too_long_ends_with_an_ellipsis_at_the_end_of_the_column() {
            let text = rendered_text(&model_with_socket(&long_socket()));

            // The origin column starts right after the ellipsis and the column spacing
            assert!(text.contains("/ipc/xxx"), "{text}");
            assert!(text.contains("x… Discovered"), "{text}");
            assert!(!text.contains("node.socket"), "{text}");
        }

        #[test]
        fn value_column_stops_at_its_maximum_width_on_a_wide_terminal() {
            let buffer = rendered_buffer_with_size(&model_with_socket(&long_socket()), 160, 12);
            let text = lines(&buffer).join("\n");

            // "/ipc/" and the ellipsis take 6 of the maximum width, the origin follows right after
            let shown_value = format!("/ipc/{}…", "x".repeat(VALUE_MAX_WIDTH as usize - 6));
            assert!(
                text.contains(&format!("{shown_value} Discovered")),
                "{text}"
            );
        }

        #[test]
        fn edited_value_too_long_hides_its_start_to_show_the_cursor_at_the_end() {
            let mut model = model_with_socket(&long_socket());
            model.update(Action::Edit);

            let buffer = rendered_buffer(&model);
            let text = lines(&buffer).join("\n");

            // The cursor is on the last cell of the column, right before the column spacing
            assert!(
                is_reversed(&buffer, "node.socket  Discovered", 11),
                "{text}"
            );
            assert!(!text.contains("/ipc/"), "{text}");
        }

        #[test]
        fn edited_value_too_long_shows_its_start_when_the_cursor_is_at_the_start() {
            let mut model = model_with_socket(&long_socket());
            model.update(Action::Edit);
            model.update(Action::Home);

            let buffer = rendered_buffer(&model);
            let text = lines(&buffer).join("\n");

            assert!(is_reversed(&buffer, "/ipc/", 0), "{text}");
            assert!(text.contains("xx Discovered"), "{text}");
            assert!(!text.contains("node.socket"), "{text}");
        }
    }

    mod notice_popup {
        use super::*;

        fn model_with_notice() -> ReviewModel {
            model().with_notice("No running Cardano node found")
        }

        #[test]
        fn popup_shows_the_warning_and_how_to_go_on() {
            let text = rendered_text(&model_with_notice());

            for expected in [" Warning ", "No running Cardano node found", "could not be detected"]
            {
                assert!(
                    text.contains(expected),
                    "'{expected}' not found in:\n{text}"
                );
            }
        }

        #[test]
        fn footer_shows_the_popup_keys_help() {
            let footer = rendered_footer(&model_with_notice());

            assert!(
                footer.contains(&one_line(NOTICE_POPUP_HELP)),
                "help not found in:\n{footer}"
            );
        }
    }

    mod errors_popup {
        use super::*;

        /// Model with the "Network" row in error, its errors popup opened
        fn model_in_errors_popup() -> ReviewModel {
            let mut model = model();
            model.update(Action::FocusContinue);
            model.update(Action::Confirm);
            model
        }

        #[test]
        fn popup_lists_only_the_fields_in_error_with_their_errors() {
            let text = rendered_text(&model_in_errors_popup());

            assert!(text.contains(" 1 value to fix "), "{text}");
            assert!(text.contains("Network: Network is required"), "{text}");
            assert!(!text.contains("Socket path:"), "{text}");
        }

        #[test]
        fn footer_shows_the_chosen_field_and_the_popup_keys_help() {
            let footer = rendered_footer(&model_in_errors_popup());

            for expected in [
                "Name of the network",
                "Error: Network is required",
                &one_line(ERRORS_POPUP_HELP),
            ] {
                assert!(
                    footer.contains(expected),
                    "'{expected}' not found in:\n{footer}"
                );
            }
        }
    }
}
