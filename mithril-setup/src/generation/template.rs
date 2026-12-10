//! Rendering of text templates with `{{NAME}}` placeholders

use crate::generation::{GenerationError, is_valid_variable_name};

/// Replace the `{{NAME}}` placeholders of the template with their values
///
/// A placeholder is `{{` and `}}` around a valid variable name (`[A-Z_][A-Z0-9_]*`); any other
/// `{{` is left unchanged. The template is read once, so a value holding a placeholder is not
/// replaced again.
///
/// Fails if a placeholder has no value, or if a value is not used by the template.
pub fn render(template: &str, values: &[(&str, String)]) -> Result<String, GenerationError> {
    let mut output = String::with_capacity(template.len());
    let mut used = vec![false; values.len()];
    let mut rest = template;

    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let placeholder = after_open
            .find("}}")
            .map(|end| &after_open[..end])
            .filter(|name| is_valid_variable_name(name));

        match placeholder {
            Some(name) => {
                let index = values.iter().position(|(key, _)| *key == name).ok_or_else(|| {
                    GenerationError::UnreplacedPlaceholder {
                        name: name.to_string(),
                    }
                })?;
                used[index] = true;
                output.push_str(&values[index].1);
                rest = &after_open[name.len() + 2..];
            }
            None => {
                output.push_str("{{");
                rest = after_open;
            }
        }
    }
    output.push_str(rest);

    if let Some(index) = used.iter().position(|is_used| !is_used) {
        return Err(GenerationError::UnusedValue {
            name: values[index].0.to_string(),
        });
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_a_template_without_placeholder_unchanged() {
        assert_eq!(
            "#!/usr/bin/env bash\necho done\n",
            render("#!/usr/bin/env bash\necho done\n", &[]).unwrap()
        );
    }

    #[test]
    fn replaces_every_placeholder_with_its_value() {
        let rendered = render(
            "# {{GENERATED_BY}}\n{{VARIABLES}}main \"$@\"\n# {{GENERATED_BY}}\n",
            &[
                ("GENERATED_BY", "mithril-setup 0.1.6".to_string()),
                ("VARIABLES", "NETWORK='preprod'\n".to_string()),
            ],
        )
        .unwrap();

        assert_eq!(
            "# mithril-setup 0.1.6\nNETWORK='preprod'\nmain \"$@\"\n# mithril-setup 0.1.6\n",
            rendered
        );
    }

    #[test]
    fn leaves_braces_that_are_not_placeholders_unchanged() {
        let template = "${NETWORK} {{ not a placeholder }} {{lower}} {{}} {{UNCLOSED";

        assert_eq!(template, render(template, &[]).unwrap());
    }

    #[test]
    fn does_not_replace_a_placeholder_held_by_a_value() {
        let rendered = render(
            "{{FIRST}} {{SECOND}}",
            &[("FIRST", "{{SECOND}}".to_string()), ("SECOND", "second".to_string())],
        )
        .unwrap();

        assert_eq!("{{SECOND}} second", rendered);
    }

    #[test]
    fn fails_when_a_placeholder_has_no_value() {
        assert_eq!(
            Err(GenerationError::UnreplacedPlaceholder {
                name: "VARIABLES".to_string()
            }),
            render(
                "{{GENERATED_BY}}\n{{VARIABLES}}",
                &[("GENERATED_BY", "mithril-setup".to_string())]
            )
        );
    }

    #[test]
    fn fails_when_a_value_is_not_used() {
        assert_eq!(
            Err(GenerationError::UnusedValue {
                name: "VARIABLES".to_string()
            }),
            render(
                "{{GENERATED_BY}}",
                &[
                    ("GENERATED_BY", "mithril-setup".to_string()),
                    ("VARIABLES", String::new()),
                ]
            )
        );
    }
}
