//! Environment file read by systemd through the `EnvironmentFile=` setting of a unit

/// Environment file read by systemd through the `EnvironmentFile=` setting of a unit
///
/// It holds one `NAME=value` line per variable, in the order the variables are added.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EnvironmentFile {
    variables: Vec<(String, String)>,
}

impl EnvironmentFile {
    /// Add a variable with its value
    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.variables.push((name.to_string(), value.into()));
        self
    }

    /// Add a variable only when its value is set
    pub fn with_optional(self, name: &str, value: Option<impl Into<String>>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    /// Content of the file, with the values written so that systemd reads them back unchanged
    pub fn content(&self) -> String {
        self.variables
            .iter()
            .map(|(name, value)| format!("{name}={}\n", Self::written_value(value)))
            .collect()
    }

    /// Value as written in the file
    ///
    /// systemd strips the whitespace around a value, reads a value starting with a quote as a
    /// quoted value and a backslash as an escape: such values are double quoted, with their `\`
    /// and `"` escaped.
    /// The other values are written as they are, e.g. a JSON object keeps its quotes and spaces.
    fn written_value(value: &str) -> String {
        let read_unchanged = !value.starts_with(['"', '\''])
            && !value.contains(['\\', '\n'])
            && value.trim() == value;
        if read_unchanged {
            return value.to_string();
        }

        let escaped = value.replace('\\', r"\\").replace('"', r#"\""#);
        format!("\"{escaped}\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_one_line_per_variable_in_the_order_they_are_added() {
        let file = EnvironmentFile::default()
            .with("NETWORK", "preview")
            .with("RUN_INTERVAL", 60000.to_string())
            .with("DB_DIRECTORY", "/cardano/db");

        assert_eq!(
            "NETWORK=preview\nRUN_INTERVAL=60000\nDB_DIRECTORY=/cardano/db\n",
            file.content()
        );
    }

    #[test]
    fn skips_the_unset_optional_variables() {
        let file = EnvironmentFile::default()
            .with_optional("RELAY_ENDPOINT", None::<String>)
            .with_optional("STORE_RETENTION_LIMIT", Some("5"));

        assert_eq!("STORE_RETENTION_LIMIT=5\n", file.content());
    }

    #[test]
    fn writes_as_they_are_the_values_systemd_reads_unchanged() {
        for value in [
            r#"{"address": "addr_test1", "verification_key": "5b35"}"#,
            "/path/with inner space",
            "value#with$special'chars\"",
            "",
        ] {
            let file = EnvironmentFile::default().with("NAME", value);

            assert_eq!(format!("NAME={value}\n"), file.content(), "{value}");
        }
    }

    #[test]
    fn double_quotes_the_values_systemd_would_change() {
        for (value, written) in [
            (r#""quoted" start"#, r#""\"quoted\" start""#),
            ("'single' start", r#""'single' start""#),
            (r"back\slash", r#""back\\slash""#),
            ("  surrounding spaces ", r#""  surrounding spaces ""#),
            ("new\nline", "\"new\nline\""),
        ] {
            let file = EnvironmentFile::default().with("NAME", value);

            assert_eq!(format!("NAME={written}\n"), file.content(), "{value}");
        }
    }
}
