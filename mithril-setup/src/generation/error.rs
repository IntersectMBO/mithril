//! Errors of the generation of the setup artifacts

/// Reasons why a setup artifact could not be generated
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GenerationError {
    /// A shell variable name is not made of uppercase letters, digits and underscores
    #[error("Invalid shell variable name: '{name}'")]
    InvalidName {
        /// The invalid name
        name: String,
    },

    /// A shell variable is declared more than once
    #[error("Shell variable declared more than once: '{name}'")]
    DuplicateName {
        /// The duplicated name
        name: String,
    },

    /// The value of a shell variable holds a newline
    #[error("The value of the shell variable '{name}' holds a newline")]
    MultilineValue {
        /// The name of the variable
        name: String,
    },

    /// A section title or a comment holds a newline
    #[error("A section title or a comment holds a newline: '{text}'")]
    MultilineText {
        /// The text holding a newline
        text: String,
    },

    /// A value required by the artifact is not set in the store
    #[error("The value of '{key}' is required, but it is not set")]
    MissingRequiredValue {
        /// The store key of the value
        key: String,
    },

    /// A placeholder of the template has no value
    #[error("The placeholder '{{{{{name}}}}}' of the template has no value")]
    UnreplacedPlaceholder {
        /// The name of the placeholder
        name: String,
    },

    /// A value is given for a placeholder that the template does not hold
    #[error("The value of '{name}' is not used by the template")]
    UnusedValue {
        /// The name of the value
        name: String,
    },
}
