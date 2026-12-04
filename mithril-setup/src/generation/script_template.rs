//! Shell script template filled with the setup values

use std::collections::{BTreeMap, BTreeSet};

/// Shell script with `{{NAME}}` placeholders, filled with the setup values
///
/// A placeholder is replaced by its value as a single-quoted shell word, read literally by the
/// shell, so it goes where a whole word is expected, e.g. `SIGNER_USER={{SIGNER_USER}}`.
/// The template stays a valid script, the shell reads an unfilled placeholder as plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptTemplate {
    template: &'static str,
    values: BTreeMap<String, String>,
}

impl ScriptTemplate {
    const PLACEHOLDER_START: &str = "{{";
    const PLACEHOLDER_END: &str = "}}";

    /// Template of the given script, e.g. loaded with `include_str!`
    pub fn new(template: &'static str) -> Self {
        Self {
            template,
            values: BTreeMap::new(),
        }
    }

    /// Set the value of the placeholder with the given name
    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.values.insert(name.to_string(), value.into());
        self
    }

    /// Script with each placeholder replaced by its value
    ///
    /// Fails when a placeholder has no value, or a value has no placeholder.
    pub fn render(&self) -> Result<String, String> {
        let mut script = String::with_capacity(self.template.len());
        let mut filled_names = BTreeSet::new();
        let mut rest = self.template;

        while let Some(start) = rest.find(Self::PLACEHOLDER_START) {
            script.push_str(&rest[..start]);
            let after_start = &rest[start + Self::PLACEHOLDER_START.len()..];
            let end = after_start.find(Self::PLACEHOLDER_END).ok_or_else(|| {
                "The script template has a placeholder without its closing '}}'".to_string()
            })?;
            let name = &after_start[..end];
            let value = self
                .values
                .get(name)
                .ok_or_else(|| format!("No value for the placeholder '{name}' of the script"))?;

            script.push_str(&Self::shell_word(value));
            filled_names.insert(name);
            rest = &after_start[end + Self::PLACEHOLDER_END.len()..];
        }
        script.push_str(rest);

        match self.values.keys().find(|name| !filled_names.contains(name.as_str())) {
            Some(name) => Err(format!("The script has no placeholder '{name}'")),
            None => Ok(script),
        }
    }

    /// The value as a single-quoted shell word, its single quotes written as `'\''`
    fn shell_word(value: &str) -> String {
        format!("'{}'", value.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_each_placeholder_with_its_value_as_a_single_quoted_word() {
        let template = ScriptTemplate::new("USER={{USER}}\nDIR={{DIR}}\necho \"$USER\" {{USER}}\n")
            .with("USER", "cardano")
            .with("DIR", "/opt/mithril");

        assert_eq!(
            Ok("USER='cardano'\nDIR='/opt/mithril'\necho \"$USER\" 'cardano'\n".to_string()),
            template.render()
        );
    }

    #[test]
    fn keeps_a_script_without_placeholders_unchanged() {
        let script = "#!/usr/bin/env bash\nset -euo pipefail\necho \"${HOME}\"\n";

        assert_eq!(Ok(script.to_string()), ScriptTemplate::new(script).render());
    }

    #[test]
    fn writes_the_values_so_that_the_shell_reads_them_literally() {
        for (value, word) in [
            ("$HOME and `date`", "'$HOME and `date`'"),
            ("with \"double\" quotes", "'with \"double\" quotes'"),
            ("it's", r"'it'\''s'"),
            ("", "''"),
        ] {
            let template = ScriptTemplate::new("VALUE={{VALUE}}").with("VALUE", value);

            assert_eq!(Ok(format!("VALUE={word}")), template.render(), "{value}");
        }
    }

    #[test]
    fn fails_when_a_placeholder_has_no_value() {
        let template = ScriptTemplate::new("USER={{USER}}\nDIR={{DIR}}").with("USER", "cardano");

        assert_eq!(
            Err("No value for the placeholder 'DIR' of the script".to_string()),
            template.render()
        );
    }

    #[test]
    fn fails_when_a_value_has_no_placeholder() {
        let template = ScriptTemplate::new("USER={{USER}}")
            .with("USER", "cardano")
            .with("DIR", "/opt/mithril");

        assert_eq!(
            Err("The script has no placeholder 'DIR'".to_string()),
            template.render()
        );
    }

    #[test]
    fn fails_when_a_placeholder_is_not_closed() {
        let template = ScriptTemplate::new("USER={{USER").with("USER", "cardano");

        assert!(template.render().is_err());
    }
}
