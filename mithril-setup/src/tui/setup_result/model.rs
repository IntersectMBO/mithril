//! Pure model of the result screen

/// Introduction of the command to run
pub const COMMAND_INTRO: &str = "Run this command to finish the setup:";

/// Indentation of the command, so it stands out from the texts around it
pub const COMMAND_INDENT: &str = "  ";

/// Result of the setup shown to the user
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupResult {
    /// What the setup produced
    pub message: &'static str,

    /// Command the user runs to finish the setup
    pub command: &'static str,
}

impl SetupResult {
    /// Text printed in the terminal once the screen is exited, the screen being cleared
    pub fn text_printed_on_exit(&self) -> String {
        format!(
            "{}\n{COMMAND_INTRO}\n{COMMAND_INDENT}{}",
            self.message, self.command
        )
    }
}

/// Actions the user can perform on the result screen
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Close the result screen, ending the setup
    Exit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printed_text_has_the_message_then_the_indented_command() {
        let setup_result = SetupResult {
            message: "Script generated",
            command: "./setup.sh",
        };

        assert_eq!(
            format!("Script generated\n{COMMAND_INTRO}\n  ./setup.sh"),
            setup_result.text_printed_on_exit()
        );
    }
}
