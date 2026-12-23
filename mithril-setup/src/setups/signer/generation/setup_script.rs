//! Generation of the setup script of the Mithril signer
//!
//! The script is a static template, [SIGNER_SETUP_TEMPLATE], whose only generated part is a
//! block of shell variables at its top: the values of the store, that the operator can review
//! and change before running the script.

use chrono::{DateTime, SecondsFormat, Utc};

use crate::generation::{GenerationError, ShellVariables, render, shell_quote};
use crate::schema::{FieldSpec, Presence};
use crate::setups::signer::{
    AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, CARDANO_SHELLEY_GENESIS_FILE,
    DATA_STORES_DIRECTORY, DB_DIRECTORY, DMQ_HOST_ADDR, DMQ_INSTALL_DIR, DMQ_NETWORK_MAGIC,
    DMQ_NODE_SOCKET_PATH, DMQ_PORT, DMQ_RELAY_PEERS, DMQ_VERSION, ENABLE_METRICS_SERVER,
    ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_TYPE, KES_SECRET_KEY_PATH, METRICS_SERVER_IP,
    METRICS_SERVER_PORT, MITHRIL_DISTRIBUTION, MITHRIL_INSTALL_DIR, NETWORK, NETWORK_MAGIC,
    OPERATIONAL_CERTIFICATE_PATH, PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG, RELAY_ENDPOINT,
    RUN_INTERVAL, SERVICE_USER, STORE_RETENTION_LIMIT, signer_schema,
};
use crate::store::Store;

/// Name of the generated setup script
pub const SIGNER_SETUP_SCRIPT_NAME: &str = "mithril-signer-setup.sh";

/// Template of the setup script, with the `{{GENERATED_BY}}`, `{{GENERATED_AT}}`,
/// `{{VARIABLES}}` and `{{REQUIRED_VARS}}` placeholders
pub(super) const SIGNER_SETUP_TEMPLATE: &str = include_str!("mithril-signer-setup.template.sh");

/// Store keys passed to the signer service, as environment variables named after them
pub(super) const SIGNER_ENV_KEYS: &[&str] = &[
    CARDANO_NODE_SOCKET_PATH,
    DB_DIRECTORY,
    NETWORK,
    NETWORK_MAGIC,
    KES_SECRET_KEY_PATH,
    OPERATIONAL_CERTIFICATE_PATH,
    AGGREGATOR_ENDPOINT,
    RELAY_ENDPOINT,
    ERA_READER_ADAPTER_TYPE,
    ERA_READER_ADAPTER_PARAMS,
    PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
    DATA_STORES_DIRECTORY,
    STORE_RETENTION_LIMIT,
    RUN_INTERVAL,
    ENABLE_METRICS_SERVER,
    METRICS_SERVER_IP,
    METRICS_SERVER_PORT,
    DMQ_NODE_SOCKET_PATH,
    DMQ_NETWORK_MAGIC,
];

/// Name of the array of the variables passed to the signer service
pub(super) const SIGNER_ENV_VARS: &str = "SIGNER_ENV_VARS";

/// A variable of the generated block
pub(super) enum Variable {
    /// The value of a store key, in a variable named after the key
    Key(&'static str),

    /// A value fixed by the generator, that the script checks is not empty, see `REQUIRED_VARS`
    Constant {
        name: &'static str,
        value: &'static str,
        comment: Option<&'static str>,
        passed_to_signer: bool,
    },
}

/// Variables of the signer, grouped in sections, keys in the order of [signer_schema]
pub(super) const SIGNER_SECTIONS: &[(&str, &[Variable])] = &[
    (
        "Installation",
        &[
            Variable::Key(SERVICE_USER),
            Variable::Key(MITHRIL_DISTRIBUTION),
            Variable::Key(MITHRIL_INSTALL_DIR),
        ],
    ),
    (
        "Cardano node",
        &[
            Variable::Key(CARDANO_NODE_SOCKET_PATH),
            Variable::Key(DB_DIRECTORY),
            Variable::Key(NETWORK),
            Variable::Key(NETWORK_MAGIC),
            // Required by the signer configuration, but never read: the signer observes the
            // chain with Pallas, which does not run the Cardano CLI
            Variable::Constant {
                name: "CARDANO_CLI_PATH",
                value: "cardano-cli",
                comment: Some("required by the signer configuration, unused with Pallas"),
                passed_to_signer: true,
            },
            Variable::Key(KES_SECRET_KEY_PATH),
            Variable::Key(OPERATIONAL_CERTIFICATE_PATH),
        ],
    ),
    (
        "Mithril network",
        &[
            Variable::Key(AGGREGATOR_ENDPOINT),
            Variable::Key(RELAY_ENDPOINT),
            Variable::Key(ERA_READER_ADAPTER_TYPE),
            Variable::Key(ERA_READER_ADAPTER_PARAMS),
            Variable::Key(PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG),
        ],
    ),
    (
        "Mithril signer",
        &[
            Variable::Key(DATA_STORES_DIRECTORY),
            Variable::Key(STORE_RETENTION_LIMIT),
            Variable::Key(RUN_INTERVAL),
            Variable::Key(ENABLE_METRICS_SERVER),
            Variable::Key(METRICS_SERVER_IP),
            Variable::Key(METRICS_SERVER_PORT),
        ],
    ),
    (
        "DMQ node of the block producer",
        &[
            Variable::Key(DMQ_VERSION),
            Variable::Key(DMQ_INSTALL_DIR),
            Variable::Key(DMQ_NODE_SOCKET_PATH),
            Variable::Key(DMQ_NETWORK_MAGIC),
            Variable::Key(CARDANO_SHELLEY_GENESIS_FILE),
            Variable::Key(DMQ_HOST_ADDR),
            Variable::Key(DMQ_PORT),
            Variable::Key(DMQ_RELAY_PEERS),
        ],
    ),
];

/// Name of the shell variable holding the value of a store key
pub(super) fn variable_name(key: &str) -> String {
    key.to_uppercase()
}

/// Generate the setup script of the Mithril signer from the values of the given store, dated now
///
/// Fails if a value required by the signer schema is not set.
pub fn signer_setup_script(store: &Store) -> Result<String, GenerationError> {
    render_signer_setup_script(
        store,
        &format!("mithril-setup {}", env!("CARGO_PKG_VERSION")),
        Utc::now(),
    )
}

pub(super) fn render_signer_setup_script(
    store: &Store,
    generated_by: &str,
    generated_at: DateTime<Utc>,
) -> Result<String, GenerationError> {
    let schema = signer_schema();
    let mut variables = ShellVariables::new();
    let mut signer_env_vars = Vec::new();
    let mut required_vars = Vec::new();

    for (title, section) in SIGNER_SECTIONS {
        variables.section(title);

        for variable in *section {
            match variable {
                Variable::Key(key) => {
                    let spec = field_spec(&schema, key);
                    let name = variable_name(key);
                    let value = store.get(key).map(|entry| entry.value.as_str());
                    match (spec.presence, value) {
                        (Presence::Required, Some(value)) => {
                            variables.variable(&name, value, None);
                            required_vars.push(name.clone());
                        }
                        (Presence::Required, None) => {
                            return Err(GenerationError::MissingRequiredValue {
                                key: key.to_string(),
                            });
                        }
                        (Presence::Optional, value) => {
                            let comment = format!("optional: {}", spec.label);
                            variables.variable(&name, value.unwrap_or_default(), Some(&comment));
                        }
                    }
                    if SIGNER_ENV_KEYS.contains(key) {
                        signer_env_vars.push(name);
                    }
                }
                Variable::Constant {
                    name,
                    value,
                    comment,
                    passed_to_signer,
                } => {
                    variables.variable(name, value, *comment);
                    required_vars.push(name.to_string());
                    if *passed_to_signer {
                        signer_env_vars.push(name.to_string());
                    }
                }
            }
        }
    }
    // Last section, right before the static part: the variables passed to the signer are all
    // known once its sections are rendered
    variables
        .section("Variables written in the env file of the signer service, when not empty")
        .array(SIGNER_ENV_VARS, &signer_env_vars);

    let required_vars: Vec<String> = required_vars.iter().map(|name| shell_quote(name)).collect();
    render(
        SIGNER_SETUP_TEMPLATE,
        &[
            ("GENERATED_BY", generated_by.to_string()),
            (
                "GENERATED_AT",
                generated_at.to_rfc3339_opts(SecondsFormat::Secs, true),
            ),
            ("VARIABLES", variables.render()?),
            ("REQUIRED_VARS", required_vars.join(" ")),
        ],
    )
}

/// Spec of a key of the signer schema
///
/// Panics if the key is not in the schema: the sections only list keys of the schema, which the
/// tests check.
pub(super) fn field_spec<'a>(schema: &'a [FieldSpec], key: &str) -> &'a FieldSpec {
    schema
        .iter()
        .find(|spec| spec.key == key)
        .unwrap_or_else(|| panic!("'{key}' is not a key of the signer schema"))
}
