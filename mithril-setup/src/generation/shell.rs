//! Rendering of shell variables

use std::collections::BTreeSet;

use crate::generation::GenerationError;

/// Quote a value so that a POSIX shell reads it unchanged
///
/// The value is put between single quotes, and every `'` becomes `'\''`.
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Tell whether the given name is a valid shell variable name: `[A-Z_][A-Z0-9_]*`
pub(crate) fn is_valid_variable_name(name: &str) -> bool {
    let mut chars = name.chars();

    chars
        .next()
        .is_some_and(|first| first.is_ascii_uppercase() || first == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Section {
        title: String,
    },
    Variable {
        name: String,
        value: String,
        comment: Option<String>,
    },
    Array {
        name: String,
        items: Vec<String>,
    },
}

/// Ordered builder of a block of shell variable assignments
///
/// The block is validated when rendered: names must be valid and unique, and neither values nor
/// texts can hold a newline, since every assignment must fit on one line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellVariables {
    items: Vec<Item>,
}

impl ShellVariables {
    /// Create an empty block
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a new section, rendered as a `# -- <title>` comment
    pub fn section(&mut self, title: &str) -> &mut Self {
        self.items.push(Item::Section {
            title: title.to_string(),
        });
        self
    }

    /// Add a variable assignment, with an optional comment at the end of its line
    pub fn variable(&mut self, name: &str, value: &str, comment: Option<&str>) -> &mut Self {
        self.items.push(Item::Variable {
            name: name.to_string(),
            value: value.to_string(),
            comment: comment.map(str::to_string),
        });
        self
    }

    /// Add a bash array assignment
    pub fn array<S: AsRef<str>>(&mut self, name: &str, items: &[S]) -> &mut Self {
        self.items.push(Item::Array {
            name: name.to_string(),
            items: items.iter().map(|item| item.as_ref().to_string()).collect(),
        });
        self
    }

    /// Render the block, one line per section title and per assignment
    ///
    /// Sections are separated by a blank line, and the block ends with a newline.
    pub fn render(&self) -> Result<String, GenerationError> {
        let mut names = BTreeSet::new();
        let mut lines: Vec<String> = Vec::new();

        for item in &self.items {
            match item {
                Item::Section { title } => {
                    check_single_line_text(title)?;
                    if !lines.is_empty() {
                        lines.push(String::new());
                    }
                    lines.push(format!("# -- {title}"));
                }
                Item::Variable {
                    name,
                    value,
                    comment,
                } => {
                    check_name(name, &mut names)?;
                    check_single_line_value(name, value)?;
                    let assignment = format!("{name}={}", shell_quote(value));
                    match comment {
                        Some(comment) => {
                            check_single_line_text(comment)?;
                            lines.push(format!("{assignment}  # {comment}"));
                        }
                        None => lines.push(assignment),
                    }
                }
                Item::Array { name, items } => {
                    check_name(name, &mut names)?;
                    for item in items {
                        check_single_line_value(name, item)?;
                    }
                    let quoted: Vec<String> = items.iter().map(|item| shell_quote(item)).collect();
                    lines.push(format!("{name}=({})", quoted.join(" ")));
                }
            }
        }

        Ok(lines.iter().map(|line| format!("{line}\n")).collect())
    }
}

fn check_name(name: &str, names: &mut BTreeSet<String>) -> Result<(), GenerationError> {
    if !is_valid_variable_name(name) {
        return Err(GenerationError::InvalidName {
            name: name.to_string(),
        });
    }
    if !names.insert(name.to_string()) {
        return Err(GenerationError::DuplicateName {
            name: name.to_string(),
        });
    }

    Ok(())
}

fn check_single_line_value(name: &str, value: &str) -> Result<(), GenerationError> {
    if value.contains(['\n', '\r']) {
        return Err(GenerationError::MultilineValue {
            name: name.to_string(),
        });
    }

    Ok(())
}

fn check_single_line_text(text: &str) -> Result<(), GenerationError> {
    if text.contains(['\n', '\r']) {
        return Err(GenerationError::MultilineText {
            text: text.to_string(),
        });
    }

    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use super::*;

    const JSON_VALUE: &str =
        r#"{"address": "addr_test1", "note": "it's $HOME and `ls` \n not a newline"}"#;

    /// Run the given script with bash and return its standard output, or `None` without bash
    fn run_bash(script: &str) -> Option<String> {
        let output = Command::new("bash").arg("-c").arg(script).output().ok()?;
        assert!(
            output.status.success(),
            "bash failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        Some(String::from_utf8(output.stdout).unwrap())
    }

    mod shell_quote {
        use super::*;

        #[test]
        fn wraps_a_plain_value_in_single_quotes() {
            assert_eq!("'preprod'", shell_quote("preprod"));
        }

        #[test]
        fn wraps_an_empty_value_in_single_quotes() {
            assert_eq!("''", shell_quote(""));
        }

        #[test]
        fn escapes_single_quotes() {
            assert_eq!(r"'it'\''s'", shell_quote("it's"));
        }

        #[test]
        fn leaves_double_quotes_dollars_and_spaces_unchanged() {
            assert_eq!(
                r#"'{"key": "$value"}'"#,
                shell_quote(r#"{"key": "$value"}"#)
            );
        }

        #[test]
        fn is_read_unchanged_by_bash() {
            let script = format!("printf '%s' {}", shell_quote(JSON_VALUE));

            if let Some(output) = run_bash(&script) {
                assert_eq!(JSON_VALUE, output);
            }
        }
    }

    mod is_valid_variable_name {
        use super::*;

        #[test]
        fn accepts_uppercase_letters_digits_and_underscores() {
            for name in ["NETWORK", "_NETWORK", "NETWORK_MAGIC", "A1", "_"] {
                assert!(is_valid_variable_name(name), "'{name}' should be valid");
            }
        }

        #[test]
        fn rejects_other_names() {
            for name in ["", "network", "1NETWORK", "NETWORK-MAGIC", "NET WORK", "NÉTWORK"] {
                assert!(!is_valid_variable_name(name), "'{name}' should be invalid");
            }
        }
    }

    mod shell_variables {
        use super::*;

        #[test]
        fn renders_nothing_when_empty() {
            assert_eq!("", ShellVariables::new().render().unwrap());
        }

        #[test]
        fn renders_sections_variables_and_arrays_in_order() {
            let mut variables = ShellVariables::new();
            variables
                .section("Installation")
                .variable("SERVICE_USER", "cardano", None)
                .section("Mithril network")
                .variable("RELAY_ENDPOINT", "", Some("optional: Relay endpoint"))
                .array("SIGNER_ENV_VARS", &["NETWORK", "RELAY_ENDPOINT"]);

            assert_eq!(
                "# -- Installation\n\
                 SERVICE_USER='cardano'\n\
                 \n\
                 # -- Mithril network\n\
                 RELAY_ENDPOINT=''  # optional: Relay endpoint\n\
                 SIGNER_ENV_VARS=('NETWORK' 'RELAY_ENDPOINT')\n",
                variables.render().unwrap()
            );
        }

        #[test]
        fn renders_an_empty_array() {
            let mut variables = ShellVariables::new();
            variables.array::<&str>("EMPTY", &[]);

            assert_eq!("EMPTY=()\n", variables.render().unwrap());
        }

        #[test]
        fn renders_values_with_quotes_dollars_and_spaces_quoted() {
            let mut variables = ShellVariables::new();
            variables.variable("PARAMS", r#"{"key": "it's $HOME"}"#, None);

            assert_eq!(
                "PARAMS='{\"key\": \"it'\\''s $HOME\"}'\n",
                variables.render().unwrap()
            );
        }

        #[test]
        fn renders_a_block_that_bash_reads_unchanged() {
            let mut variables = ShellVariables::new();
            variables
                .section("Values")
                .variable("PARAMS", JSON_VALUE, Some("a JSON value"))
                .array("NAMES", &["PARAMS", "it's"]);
            let script = format!(
                "{}printf '%s|%s|%s' \"$PARAMS\" \"${{NAMES[0]}}\" \"${{NAMES[1]}}\"",
                variables.render().unwrap()
            );

            if let Some(output) = run_bash(&script) {
                assert_eq!(format!("{JSON_VALUE}|PARAMS|it's"), output);
            }
        }

        #[test]
        fn rejects_an_invalid_variable_name() {
            let mut variables = ShellVariables::new();
            variables.variable("network", "preprod", None);

            assert_eq!(
                Err(GenerationError::InvalidName {
                    name: "network".to_string()
                }),
                variables.render()
            );
        }

        #[test]
        fn rejects_an_invalid_array_name() {
            let mut variables = ShellVariables::new();
            variables.array("SIGNER-ENV-VARS", &["NETWORK"]);

            assert_eq!(
                Err(GenerationError::InvalidName {
                    name: "SIGNER-ENV-VARS".to_string()
                }),
                variables.render()
            );
        }

        #[test]
        fn rejects_a_name_declared_twice() {
            let mut variables = ShellVariables::new();
            variables
                .variable("NETWORK", "preprod", None)
                .array("NETWORK", &["preview"]);

            assert_eq!(
                Err(GenerationError::DuplicateName {
                    name: "NETWORK".to_string()
                }),
                variables.render()
            );
        }

        #[test]
        fn rejects_a_value_holding_a_newline() {
            for value in ["line 1\nline 2", "line 1\r\nline 2"] {
                let mut variables = ShellVariables::new();
                variables.variable("NETWORK", value, None);

                assert_eq!(
                    Err(GenerationError::MultilineValue {
                        name: "NETWORK".to_string()
                    }),
                    variables.render()
                );
            }
        }

        #[test]
        fn rejects_an_array_item_holding_a_newline() {
            let mut variables = ShellVariables::new();
            variables.array("NAMES", &["NETWORK", "line 1\nline 2"]);

            assert_eq!(
                Err(GenerationError::MultilineValue {
                    name: "NAMES".to_string()
                }),
                variables.render()
            );
        }

        #[test]
        fn rejects_a_section_title_holding_a_newline() {
            let mut variables = ShellVariables::new();
            variables.section("Mithril\nnetwork");

            assert_eq!(
                Err(GenerationError::MultilineText {
                    text: "Mithril\nnetwork".to_string()
                }),
                variables.render()
            );
        }

        #[test]
        fn rejects_a_comment_holding_a_newline() {
            let mut variables = ShellVariables::new();
            variables.variable("NETWORK", "preprod", Some("Cardano\nnetwork"));

            assert_eq!(
                Err(GenerationError::MultilineText {
                    text: "Cardano\nnetwork".to_string()
                }),
                variables.render()
            );
        }
    }
}
