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
const SIGNER_SETUP_TEMPLATE: &str = include_str!("mithril-signer-setup.template.sh");

/// Store keys passed to the signer service, as environment variables named after them
const SIGNER_ENV_KEYS: &[&str] = &[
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
const SIGNER_ENV_VARS: &str = "SIGNER_ENV_VARS";

/// A variable of the generated block
enum Variable {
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
const SIGNER_SECTIONS: &[(&str, &[Variable])] = &[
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
fn variable_name(key: &str) -> String {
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

fn render_signer_setup_script(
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
fn field_spec<'a>(schema: &'a [FieldSpec], key: &str) -> &'a FieldSpec {
    schema
        .iter()
        .find(|spec| spec.key == key)
        .unwrap_or_else(|| panic!("'{key}' is not a key of the signer schema"))
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use chrono::Timelike;

    use crate::store::Origin;
    use crate::test_dir;

    use super::*;

    const GENERATED_BY: &str = "mithril-setup TEST";

    /// Fixed generation date of the tests, so that the generated script does not change
    fn generated_at() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z").unwrap().to_utc()
    }

    /// Store keys used by the script only, not passed to the signer service
    const SCRIPT_KEYS: &[&str] = &[
        SERVICE_USER,
        MITHRIL_DISTRIBUTION,
        MITHRIL_INSTALL_DIR,
        DMQ_VERSION,
        DMQ_INSTALL_DIR,
        CARDANO_SHELLEY_GENESIS_FILE,
        DMQ_HOST_ADDR,
        DMQ_PORT,
        DMQ_RELAY_PEERS,
    ];

    /// Store keys of the given variables
    fn keys(variables: &[Variable]) -> Vec<&'static str> {
        variables
            .iter()
            .filter_map(|variable| match variable {
                Variable::Key(key) => Some(*key),
                Variable::Constant { .. } => None,
            })
            .collect()
    }

    /// Expected script for [full_store], regenerated with `UPDATE_GOLDEN_FILES=1`
    const GOLDEN_SCRIPT_PATH: &str = "src/setups/signer/mithril-signer-setup.golden.sh";

    /// Store with every value of the signer schema set, but the optional relay endpoint, for a
    /// block producer and its DMQ node
    fn full_store() -> Store {
        let mut store = Store::default();
        for (key, value) in [
            (SERVICE_USER, "cardano"),
            (MITHRIL_DISTRIBUTION, "latest"),
            (MITHRIL_INSTALL_DIR, "/opt/mithril"),
            (CARDANO_NODE_SOCKET_PATH, "/cardano/ipc/node.socket"),
            (DB_DIRECTORY, "/cardano/db"),
            (NETWORK, "preprod"),
            (NETWORK_MAGIC, "1"),
            (KES_SECRET_KEY_PATH, "/cardano/keys/kes.skey"),
            (OPERATIONAL_CERTIFICATE_PATH, "/cardano/keys/node.cert"),
            (
                AGGREGATOR_ENDPOINT,
                "https://aggregator.release-preprod.api.mithril.network/aggregator",
            ),
            (ERA_READER_ADAPTER_TYPE, "cardano-chain"),
            (
                ERA_READER_ADAPTER_PARAMS,
                r#"{"address":"addr_test1era","verification_key":"5b_era"}"#,
            ),
            (
                PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
                r#"{"type":"cardano-chain","address":"addr_test1pc","verification_key":"5b_pc"}"#,
            ),
            (DATA_STORES_DIRECTORY, "/opt/mithril/stores"),
            (STORE_RETENTION_LIMIT, "5"),
            (RUN_INTERVAL, "60000"),
            (ENABLE_METRICS_SERVER, "true"),
            (METRICS_SERVER_IP, "0.0.0.0"),
            (METRICS_SERVER_PORT, "9090"),
            (DMQ_VERSION, "0.8.0.0"),
            (DMQ_INSTALL_DIR, "/opt/dmq"),
            (DMQ_NODE_SOCKET_PATH, "/dmq/ipc/node.socket"),
            (DMQ_NETWORK_MAGIC, "2147483649"),
            (
                CARDANO_SHELLEY_GENESIS_FILE,
                "/cardano/config/shelley-genesis.json",
            ),
            (DMQ_HOST_ADDR, "192.168.1.60"),
            (DMQ_PORT, "6161"),
            (DMQ_RELAY_PEERS, "192.168.1.30:6161"),
        ] {
            store.set(key, value, Origin::Guessed);
        }
        store
    }

    fn script(store: &Store) -> String {
        render_signer_setup_script(store, GENERATED_BY, generated_at()).unwrap()
    }

    /// Line of the script assigning the given variable
    fn assignment<'a>(script: &'a str, name: &str) -> Option<&'a str> {
        script.lines().find(|line| line.starts_with(&format!("{name}=")))
    }

    /// Names of the given array of the script
    fn array_items(script: &str, array: &str) -> Vec<String> {
        let line = assignment(script, array).unwrap_or_else(|| panic!("{array} is not assigned"));
        line.trim_start_matches(&format!("{array}=("))
            .trim_end_matches(')')
            .split_whitespace()
            .map(|name| name.trim_matches('\'').to_string())
            .collect()
    }

    /// Names of the `SIGNER_ENV_VARS` array of the script
    fn signer_env_vars(script: &str) -> Vec<String> {
        array_items(script, SIGNER_ENV_VARS)
    }

    /// Write the script in a test directory, and return its path
    fn write_script(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join(SIGNER_SETUP_SCRIPT_NAME);
        std::fs::write(&path, script).unwrap();
        path
    }

    /// Commands run after sourcing the script: the script runs as a user whatever the user of
    /// the tests, and `sudo` is stubbed so that the tests never raise their privileges: it
    /// prints its command line, then runs the command (but for `sudo -v`)
    const AS_USER_WITH_SUDO_STUB: &str = "is_root() { return 1; }\n\
         sudo() { echo \"sudo $*\"; if [[ \"$1\" != '-v' ]]; then \"$@\"; fi; }\n";

    /// Source the given script with bash, run as a user with `sudo` stubbed (see
    /// [AS_USER_WITH_SUDO_STUB]), then run the given commands, and return their standard output,
    /// or `None` without bash
    fn run_sourced(script_path: &Path, commands: &str) -> Option<String> {
        let output = Command::new("bash")
            .arg("-c")
            .arg(format!("source \"$1\"\n{AS_USER_WITH_SUDO_STUB}{commands}"))
            .arg("bash")
            .arg(script_path)
            .output()
            .ok()?;
        assert!(
            output.status.success(),
            "bash failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        Some(String::from_utf8(output.stdout).unwrap())
    }

    mod layout {
        use super::*;

        #[test]
        fn sections_list_every_key_of_the_signer_schema_in_its_order() {
            let section_keys: Vec<&str> = SIGNER_SECTIONS
                .iter()
                .flat_map(|(_, variables)| keys(variables))
                .collect();
            let schema_keys: Vec<&str> = signer_schema().iter().map(|spec| spec.key).collect();

            assert_eq!(schema_keys, section_keys);
        }

        #[test]
        fn every_key_of_the_signer_schema_is_passed_to_the_signer_or_used_by_the_script() {
            for spec in signer_schema() {
                let lists = [SIGNER_ENV_KEYS, SCRIPT_KEYS];
                assert_eq!(
                    1,
                    lists.iter().filter(|list| list.contains(&spec.key)).count(),
                    "'{}' must be in exactly one of SIGNER_ENV_KEYS and SCRIPT_KEYS",
                    spec.key
                );
            }
        }
    }

    mod variables {
        use super::*;

        #[test]
        fn script_only_values_are_rendered_from_the_store_and_not_passed_to_the_signer() {
            let mut store = full_store();
            store.set(SERVICE_USER, "cnode", Origin::User);
            store.set(MITHRIL_DISTRIBUTION, "unstable", Origin::User);
            store.set(MITHRIL_INSTALL_DIR, "/srv/mithril", Origin::User);

            let script = script(&store);

            assert_eq!(
                Some("SERVICE_USER='cnode'"),
                assignment(&script, "SERVICE_USER")
            );
            assert_eq!(
                Some("MITHRIL_DISTRIBUTION='unstable'"),
                assignment(&script, "MITHRIL_DISTRIBUTION")
            );
            assert_eq!(
                Some("MITHRIL_INSTALL_DIR='/srv/mithril'"),
                assignment(&script, "MITHRIL_INSTALL_DIR")
            );
            let signer_env_vars = signer_env_vars(&script);
            for name in ["SERVICE_USER", "MITHRIL_DISTRIBUTION", "MITHRIL_INSTALL_DIR"] {
                assert!(
                    !signer_env_vars.contains(&name.to_string()),
                    "{name} must not be passed to the signer"
                );
            }
        }

        #[test]
        fn cardano_cli_path_is_rendered_and_passed_to_the_signer() {
            let script = script(&full_store());

            assert_eq!(
                Some(
                    "CARDANO_CLI_PATH='cardano-cli'  # required by the signer configuration, unused with Pallas"
                ),
                assignment(&script, "CARDANO_CLI_PATH")
            );
            assert!(signer_env_vars(&script).contains(&"CARDANO_CLI_PATH".to_string()));
        }

        #[test]
        fn every_signer_env_key_is_rendered_and_passed_to_the_signer() {
            let store = full_store();
            let script = script(&store);
            let signer_env_vars = signer_env_vars(&script);

            for key in SIGNER_ENV_KEYS {
                let name = variable_name(key);
                let value = store.get(key).map(|entry| entry.value.as_str()).unwrap_or_default();
                let line =
                    assignment(&script, &name).unwrap_or_else(|| panic!("{name} is not assigned"));
                assert!(
                    line.starts_with(&format!("{name}={}", shell_quote(value))),
                    "unexpected assignment: {line}"
                );
                assert!(
                    signer_env_vars.contains(&name),
                    "{name} must be passed to the signer"
                );
            }
        }

        #[test]
        fn only_the_signer_env_keys_and_cardano_cli_path_are_passed_to_the_signer() {
            let mut expected: Vec<String> =
                SIGNER_ENV_KEYS.iter().map(|key| variable_name(key)).collect();
            expected.push("CARDANO_CLI_PATH".to_string());
            expected.sort();

            let mut signer_env_vars = signer_env_vars(&script(&full_store()));
            signer_env_vars.sort();

            assert_eq!(expected, signer_env_vars);
        }

        #[test]
        fn an_unset_optional_value_is_rendered_empty_with_its_label() {
            let script = script(&full_store());

            assert_eq!(
                Some("RELAY_ENDPOINT=''  # optional: Relay endpoint"),
                assignment(&script, "RELAY_ENDPOINT")
            );
        }

        #[test]
        fn the_script_has_no_component_switch() {
            let script = script(&full_store());

            for name in ["INSTALL_SIGNER", "INSTALL_DMQ"] {
                assert_eq!(None, assignment(&script, name), "{name}");
            }
            assert!(!script.contains("# -- Components"));
        }

        #[test]
        fn the_variables_passed_to_the_signer_are_the_last_section_of_the_generated_block() {
            let script = script(&full_store());

            let generated: Vec<&str> = script
                .lines()
                .take_while(|line| !line.starts_with("# Do not edit below this line"))
                .filter(|line| !line.is_empty() && !line.starts_with("####"))
                .collect();
            assert_eq!(
                vec![
                    "# -- Variables written in the env file of the signer service, when not empty",
                    assignment(&script, SIGNER_ENV_VARS).unwrap(),
                ],
                generated[generated.len() - 2..]
            );
        }

        #[test]
        fn the_dmq_values_are_rendered_in_the_order_of_the_schema() {
            let script = script(&full_store());

            let dmq_section: Vec<&str> = script
                .lines()
                .skip_while(|line| !line.starts_with("# -- DMQ node"))
                .take_while(|line| !line.is_empty())
                .collect();
            assert_eq!(
                vec![
                    "# -- DMQ node of the block producer",
                    "DMQ_VERSION='0.8.0.0'",
                    "DMQ_INSTALL_DIR='/opt/dmq'",
                    "DMQ_NODE_SOCKET_PATH='/dmq/ipc/node.socket'",
                    "DMQ_NETWORK_MAGIC='2147483649'",
                    "CARDANO_SHELLEY_GENESIS_FILE='/cardano/config/shelley-genesis.json'",
                    "DMQ_HOST_ADDR='192.168.1.60'",
                    "DMQ_PORT='6161'",
                    "DMQ_RELAY_PEERS='192.168.1.30:6161'  # optional: DMQ relay peers",
                ],
                dmq_section
            );
        }

        #[test]
        fn fails_when_a_required_dmq_value_is_not_set() {
            for key in [DMQ_HOST_ADDR, DMQ_NETWORK_MAGIC, NETWORK_MAGIC] {
                let mut store = full_store();
                store.unset(key);

                assert_eq!(
                    Err(GenerationError::MissingRequiredValue {
                        key: key.to_string()
                    }),
                    render_signer_setup_script(&store, GENERATED_BY, generated_at()),
                    "{key}"
                );
            }
        }

        #[test]
        fn unset_relay_peers_are_rendered_empty() {
            let mut store = full_store();
            store.unset(DMQ_RELAY_PEERS);

            let script = script(&store);

            assert_eq!(
                Some("DMQ_RELAY_PEERS=''  # optional: DMQ relay peers"),
                assignment(&script, "DMQ_RELAY_PEERS")
            );
        }

        #[test]
        fn the_dmq_socket_and_magic_are_passed_to_the_signer() {
            let signer_env_vars = signer_env_vars(&script(&full_store()));

            for name in ["DMQ_NODE_SOCKET_PATH", "DMQ_NETWORK_MAGIC"] {
                assert!(
                    signer_env_vars.contains(&name.to_string()),
                    "{signer_env_vars:?}"
                );
            }
        }

        #[test]
        fn the_required_values_and_the_constants_must_not_be_empty() {
            let script = script(&full_store());

            let line = assignment(&script, "REQUIRED_VARS").unwrap();
            for name in [
                "SERVICE_USER",
                "MITHRIL_INSTALL_DIR",
                "CARDANO_CLI_PATH",
                "NETWORK",
                "NETWORK_MAGIC",
                "DMQ_VERSION",
                "DMQ_INSTALL_DIR",
                "DMQ_HOST_ADDR",
            ] {
                assert!(
                    line.contains(&format!("'{name}'")),
                    "{name} must be required"
                );
            }
            for name in ["RELAY_ENDPOINT", "DMQ_RELAY_PEERS"] {
                assert!(!line.contains(&format!("'{name}'")), "{name} is optional");
            }
        }

        #[test]
        fn fails_when_a_required_value_is_not_set() {
            let mut store = full_store();
            store.unset(SERVICE_USER);

            assert_eq!(
                Err(GenerationError::MissingRequiredValue {
                    key: SERVICE_USER.to_string()
                }),
                render_signer_setup_script(&store, GENERATED_BY, generated_at())
            );
        }

        #[test]
        fn fails_when_a_value_holds_a_newline() {
            let mut store = full_store();
            store.set(DB_DIRECTORY, "/cardano\n/db", Origin::User);

            assert_eq!(
                Err(GenerationError::MultilineValue {
                    name: "DB_DIRECTORY".to_string()
                }),
                render_signer_setup_script(&store, GENERATED_BY, generated_at())
            );
        }

        #[test]
        fn the_generation_date_is_written_in_utc_to_the_second() {
            let script = script(&full_store());

            assert!(
                script.contains("# Generated by mithril-setup TEST on 2026-01-02T03:04:05Z.\n"),
                "{script}"
            );
        }

        #[test]
        fn the_public_script_is_generated_by_the_current_version_now() {
            let before = Utc::now().with_nanosecond(0).unwrap();
            let script = signer_setup_script(&full_store()).unwrap();
            let after = Utc::now();

            let prefix = format!(
                "# Generated by mithril-setup {} on ",
                env!("CARGO_PKG_VERSION")
            );
            let line = script
                .lines()
                .find_map(|line| line.strip_prefix(&prefix))
                .unwrap_or_else(|| panic!("No line starting with '{prefix}' in:\n{script}"));
            let generated_at = DateTime::parse_from_rfc3339(line.strip_suffix('.').unwrap())
                .unwrap()
                .to_utc();
            assert!(
                before <= generated_at && generated_at <= after,
                "{generated_at} is not between {before} and {after}"
            );
        }
    }

    mod script {
        use super::*;

        #[test]
        fn matches_the_golden_script() {
            let script = script(&full_store());
            let golden_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN_SCRIPT_PATH);

            if std::env::var_os("UPDATE_GOLDEN_FILES").is_some() {
                std::fs::write(&golden_path, &script).unwrap();
            }

            let golden = std::fs::read_to_string(&golden_path).unwrap();
            assert_eq!(
                golden, script,
                "The generated script differs from {GOLDEN_SCRIPT_PATH}, run the tests with UPDATE_GOLDEN_FILES=1 to update it"
            );
        }

        #[test]
        fn has_a_valid_bash_syntax() {
            let script_path = write_script(&test_dir!(), &script(&full_store()));

            let Ok(output) = Command::new("bash").arg("-n").arg(&script_path).output() else {
                return;
            };

            assert!(
                output.status.success(),
                "bash -n failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        #[test]
        fn can_be_sourced_without_running_the_setup() {
            let script_path = write_script(&test_dir!(), &script(&full_store()));

            if let Some(output) = run_sourced(&script_path, "printf '%s' \"$NETWORK\"") {
                assert_eq!("preprod", output);
            }
        }
    }

    mod commands {
        use super::*;

        /// Run `main` with the given arguments in a subshell, as a user with `sudo` and
        /// `systemctl` stubbed and the systemd units in the given directory, and return its
        /// output (standard and error) followed by its exit status, or `None` without bash
        fn run_main(
            script_path: &Path,
            units_dir: &Path,
            systemctl_stub: &str,
            args: &str,
        ) -> Option<String> {
            run_sourced(
                script_path,
                &format!(
                    "SYSTEMD_UNITS_DIR='{}'\n\
                     systemctl() {{ {systemctl_stub} }}\n\
                     status=0\n\
                     ( main {args} ) 2>&1 || status=$?\n\
                     echo \"exit=$status\"",
                    units_dir.display()
                ),
            )
        }

        /// `systemctl` stub of an installed service: active and enabled
        const ACTIVE_SERVICE: &str = "echo \"systemctl $*\"; return 0;";

        /// `systemctl` stub of a service that is not installed
        const MISSING_SERVICE: &str =
            "echo \"systemctl $*\"; case \"$1\" in is-active | is-enabled) return 1 ;; esac;";

        #[test]
        fn uninstall_stops_and_disables_the_signer_then_the_dmq_node_and_removes_their_units() {
            let dir = test_dir!();
            let script_path = write_script(&dir, &script(&full_store()));
            let signer_unit_path = dir.join("mithril-signer.service");
            let dmq_unit_path = dir.join("dmq-bp.service");
            std::fs::write(&signer_unit_path, "[Unit]\n").unwrap();
            std::fs::write(&dmq_unit_path, "[Unit]\n").unwrap();

            let Some(output) = run_main(&script_path, &dir, ACTIVE_SERVICE, "uninstall") else {
                return;
            };

            assert_eq!(
                format!(
                    "[mithril-signer-setup] Some commands change the system: they run as root through sudo\n\
                     sudo -v\n\
                     systemctl is-active --quiet mithril-signer\n\
                     [mithril-signer-setup] Stopping the service mithril-signer\n\
                     sudo systemctl stop mithril-signer\n\
                     systemctl stop mithril-signer\n\
                     systemctl is-enabled --quiet mithril-signer\n\
                     [mithril-signer-setup] Disabling the service mithril-signer\n\
                     sudo systemctl disable mithril-signer\n\
                     systemctl disable mithril-signer\n\
                     sudo rm -f {signer_unit}\n\
                     [mithril-signer-setup] Removed the service {signer_unit}\n\
                     systemctl is-active --quiet dmq-bp\n\
                     [mithril-signer-setup] Stopping the service dmq-bp\n\
                     sudo systemctl stop dmq-bp\n\
                     systemctl stop dmq-bp\n\
                     systemctl is-enabled --quiet dmq-bp\n\
                     [mithril-signer-setup] Disabling the service dmq-bp\n\
                     sudo systemctl disable dmq-bp\n\
                     systemctl disable dmq-bp\n\
                     sudo rm -f {dmq_unit}\n\
                     [mithril-signer-setup] Removed the service {dmq_unit}\n\
                     sudo systemctl daemon-reload\n\
                     systemctl daemon-reload\n\
                     [mithril-signer-setup] Uninstalled. Kept /opt/mithril, /opt/dmq and the signer stores in /opt/mithril/stores\n\
                     exit=0\n",
                    signer_unit = signer_unit_path.display(),
                    dmq_unit = dmq_unit_path.display()
                ),
                output
            );
            assert!(
                !signer_unit_path.exists(),
                "the signer unit must be removed"
            );
            assert!(!dmq_unit_path.exists(), "the DMQ node unit must be removed");
        }

        #[test]
        fn uninstall_succeeds_when_the_signer_is_not_installed() {
            let dir = test_dir!();
            let script_path = write_script(&dir, &script(&full_store()));

            let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "uninstall") else {
                return;
            };

            assert!(
                output.contains("The service mithril-signer is not installed"),
                "{output}"
            );
            assert!(!output.contains("systemctl stop"), "{output}");
            assert!(!output.contains("systemctl disable"), "{output}");
            assert!(output.ends_with("exit=0\n"), "{output}");
        }

        #[test]
        fn uninstall_does_not_check_the_values_of_the_installation() {
            let dir = test_dir!();
            let mut store = full_store();
            store.set(SERVICE_USER, "no-such-user-for-the-test", Origin::User);
            let script_path = write_script(&dir, &script(&store));

            let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "uninstall") else {
                return;
            };

            assert!(output.ends_with("exit=0\n"), "{output}");
        }

        #[test]
        fn help_prints_the_usage() {
            let dir = test_dir!();
            let script_path = write_script(&dir, &script(&full_store()));

            let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "--help") else {
                return;
            };

            assert!(output.contains("[install | uninstall]"), "{output}");
            assert!(!output.contains("systemctl"), "{output}");
            assert!(output.ends_with("exit=0\n"), "{output}");
        }

        #[test]
        fn an_unknown_command_fails_with_the_usage() {
            let dir = test_dir!();
            let script_path = write_script(&dir, &script(&full_store()));

            let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "remove") else {
                return;
            };

            assert!(output.contains("[install | uninstall]"), "{output}");
            assert!(
                output.contains("Error: Unknown command: 'remove'"),
                "{output}"
            );
            assert!(!output.contains("systemctl"), "{output}");
            assert!(output.ends_with("exit=1\n"), "{output}");
        }

        #[test]
        fn more_than_one_command_fails_with_the_usage() {
            let dir = test_dir!();
            let script_path = write_script(&dir, &script(&full_store()));

            let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "uninstall install")
            else {
                return;
            };

            assert!(
                output.contains("Error: Expected at most one command, got: uninstall install"),
                "{output}"
            );
            assert!(!output.contains("systemctl"), "{output}");
            assert!(output.ends_with("exit=1\n"), "{output}");
        }
    }

    mod install_directories {
        use super::*;

        /// Run the given commands after sourcing the script generated for [full_store] with the
        /// install directories `/srv/mithril` and `/srv/dmq`, with `write_file` and `jq` stubbed
        /// so that nothing is written outside the test directory, and return their output, or
        /// `None` without bash
        fn run_with_custom_directories(dir: &Path, commands: &str) -> Option<String> {
            let mut store = full_store();
            store.set(MITHRIL_INSTALL_DIR, "/srv/mithril", Origin::User);
            store.set(DMQ_INSTALL_DIR, "/srv/dmq", Origin::User);
            let script_path = write_script(dir, &script(&store));

            run_sourced(
                &script_path,
                &format!(
                    "write_file() {{ echo \"write_file $1\"; }}\n\
                     jq() {{ :; }}\n\
                     {commands}"
                ),
            )
        }

        /// `ExecStart` lines of the given output
        fn exec_start_lines(output: &str) -> Vec<&str> {
            output.lines().filter(|line| line.starts_with("ExecStart=")).collect()
        }

        #[test]
        fn the_units_run_the_binaries_of_the_install_directories() {
            let Some(output) = run_with_custom_directories(
                &test_dir!(),
                "install_systemd_unit() { printf '%s\\n' \"$2\"; }\n\
                 signer_install_service\n\
                 dmq_install_service",
            ) else {
                return;
            };

            assert_eq!(
                vec![
                    "ExecStart=/srv/mithril/mithril-signer -vvv",
                    "ExecStart=/srv/dmq/dmq-node --configuration-file /srv/dmq/config-bp.json \
                     --topology-file /srv/dmq/topology-bp.json --local-socket /dmq/ipc/node.socket \
                     --host-addr 192.168.1.60 --port 6161",
                ],
                exec_start_lines(&output)
            );
        }

        #[test]
        fn the_signer_unit_loads_the_env_file_of_the_mithril_install_directory() {
            let Some(output) = run_with_custom_directories(
                &test_dir!(),
                "install_systemd_unit() { printf '%s\\n' \"$2\"; }\nsigner_install_service",
            ) else {
                return;
            };

            assert!(
                output.contains("EnvironmentFile=/srv/mithril/mithril-signer.env\n"),
                "{output}"
            );
        }

        #[test]
        fn the_dmq_files_are_written_in_the_dmq_install_directory() {
            let Some(output) =
                run_with_custom_directories(&test_dir!(), "dmq_write_config\ndmq_write_topology")
            else {
                return;
            };

            let written: Vec<&str> = output
                .lines()
                .filter(|line| line.starts_with("write_file "))
                .collect();
            assert_eq!(
                vec![
                    "write_file /srv/dmq/config-bp.json",
                    "write_file /srv/dmq/topology-bp.json"
                ],
                written
            );
        }

        #[test]
        fn uninstall_names_the_install_directories_it_keeps() {
            let dir = test_dir!();

            let Some(output) = run_with_custom_directories(
                &dir,
                &format!(
                    "SYSTEMD_UNITS_DIR={}\n\
                     systemctl() {{ case \"$1\" in is-active | is-enabled) return 1 ;; esac; }}\n\
                     main uninstall",
                    shell_quote(&dir.display().to_string())
                ),
            ) else {
                return;
            };

            assert!(
                output.contains(
                    "Uninstalled. Kept /srv/mithril, /srv/dmq and the signer stores in \
                     /opt/mithril/stores"
                ),
                "{output}"
            );
        }
    }

    #[cfg(unix)]
    mod provided_binaries {
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        /// Paths of a test directory where the script installs the components
        struct TestPaths {
            dir: PathBuf,
            mithril_install_dir: PathBuf,
            dmq_install_dir: PathBuf,
            work_dir: PathBuf,
        }

        impl TestPaths {
            fn new(dir: PathBuf) -> Self {
                let paths = Self {
                    mithril_install_dir: dir.join("mithril"),
                    dmq_install_dir: dir.join("dmq"),
                    work_dir: dir.join("work"),
                    dir,
                };
                for path in [&paths.mithril_install_dir, &paths.dmq_install_dir, &paths.work_dir] {
                    std::fs::create_dir_all(path).unwrap();
                }
                paths
            }

            /// [full_store] with every directory of the install in the test directory
            fn store(&self) -> Store {
                let mut store = full_store();
                for (key, path) in [
                    (MITHRIL_INSTALL_DIR, self.mithril_install_dir.clone()),
                    (DMQ_INSTALL_DIR, self.dmq_install_dir.clone()),
                    (DATA_STORES_DIRECTORY, self.dir.join("stores")),
                    (DMQ_NODE_SOCKET_PATH, self.dir.join("ipc/node.socket")),
                ] {
                    store.set(key, &path.display().to_string(), Origin::User);
                }
                store
            }

            /// Write a binary, not executable, that runs the given shell command, and return its
            /// path
            fn provided_binary(&self, name: &str, command: &str) -> PathBuf {
                let path = self.dir.join("provided").join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, format!("#!/bin/sh\n{command}\n")).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
                path
            }
        }

        /// Source the script generated for the store of the given paths, run the given commands
        /// in a subshell from the test directory, with `systemctl` stubbed with an active
        /// service and `curl`, `sh` (the Mithril installer) and `id` stubbed, and return their
        /// output (standard and error) followed by their exit status, or `None` without bash
        fn run(paths: &TestPaths, commands: &str) -> Option<String> {
            let script_path = write_script(&paths.dir, &script(&paths.store()));
            run_sourced(
                &script_path,
                &format!(
                    "cd {dir}\n\
                     WORK_DIR={work_dir}\n\
                     systemctl() {{ echo \"systemctl $*\"; }}\n\
                     curl() {{ echo \"curl $*\"; return 1; }}\n\
                     sh() {{ echo \"sh $*\"; return 1; }}\n\
                     id() {{ :; }}\n\
                     status=0\n\
                     (\n{commands}\n) 2>&1 || status=$?\n\
                     echo \"exit=$status\"",
                    dir = shell_quote(&paths.dir.display().to_string()),
                    work_dir = shell_quote(&paths.work_dir.display().to_string()),
                ),
            )
        }

        mod arguments {
            use super::*;

            /// Parse the given arguments, and print the command and the binary locations
            fn parse(paths: &TestPaths, arguments: &str) -> Option<String> {
                run(
                    paths,
                    &format!(
                        "parse_arguments {arguments}\n\
                         echo \"$COMMAND|$SIGNER_BINARY_LOCATION|$DMQ_BINARY_LOCATION\""
                    ),
                )
            }

            #[test]
            fn the_locations_follow_the_command_in_both_forms() {
                let paths = TestPaths::new(test_dir!());

                let Some(output) = parse(
                    &paths,
                    "install --mithril-signer-binary-location /bin/signer \
                     --dmq-binary-location=/bin/dmq",
                ) else {
                    return;
                };

                assert_eq!("install|/bin/signer|/bin/dmq\nexit=0\n", output);
            }

            #[test]
            fn the_command_is_install_by_default() {
                let paths = TestPaths::new(test_dir!());

                let Some(output) = parse(&paths, "--dmq-binary-location /bin/dmq") else {
                    return;
                };

                assert_eq!("install||/bin/dmq\nexit=0\n", output);
            }

            #[test]
            fn a_relative_location_is_made_absolute_from_the_current_directory() {
                let paths = TestPaths::new(test_dir!());

                let Some(output) = parse(
                    &paths,
                    "--mithril-signer-binary-location target/mithril-signer",
                ) else {
                    return;
                };

                assert_eq!(
                    format!(
                        "install|{}/target/mithril-signer|\nexit=0\n",
                        paths.dir.display()
                    ),
                    output
                );
            }

            #[test]
            fn a_command_without_option_has_no_location() {
                let paths = TestPaths::new(test_dir!());

                let Some(output) = parse(&paths, "uninstall") else {
                    return;
                };

                assert_eq!("uninstall||\nexit=0\n", output);
            }

            #[test]
            fn invalid_arguments_fail_with_the_usage() {
                let paths = TestPaths::new(test_dir!());

                for (arguments, message) in [
                    ("--force", "Unknown option: '--force'"),
                    (
                        "--dmq-binary-location",
                        "--dmq-binary-location expects the path of a binary",
                    ),
                    (
                        "--dmq-binary-location --mithril-signer-binary-location /bin/signer",
                        "--dmq-binary-location expects the path of a binary",
                    ),
                    (
                        "--mithril-signer-binary-location=",
                        "--mithril-signer-binary-location expects the path of a binary",
                    ),
                    (
                        "--dmq-binary-location /bin/dmq --dmq-binary-location=/bin/dmq",
                        "--dmq-binary-location is given more than once",
                    ),
                    (
                        "uninstall --dmq-binary-location /bin/dmq",
                        "The binary locations are options of install only, not of 'uninstall'",
                    ),
                    (
                        "--mithril-signer-binary-location /bin/signer help",
                        "The binary locations are options of install only, not of 'help'",
                    ),
                ] {
                    let Some(output) = parse(&paths, arguments) else {
                        return;
                    };

                    assert!(
                        output.contains("[install | uninstall] [options]"),
                        "{output}"
                    );
                    assert!(
                        output.ends_with(&format!(
                            "[mithril-signer-setup] Error: {message}\nexit=1\n"
                        )),
                        "for {arguments}: {output}"
                    );
                }
            }

            #[test]
            fn the_usage_lists_the_options() {
                let paths = TestPaths::new(test_dir!());

                let Some(output) = run(&paths, "main --help") else {
                    return;
                };

                for option in ["--mithril-signer-binary-location", "--dmq-binary-location"] {
                    assert!(output.contains(&format!("  {option} <path>")), "{output}");
                }
                assert!(output.ends_with("exit=0\n"), "{output}");
            }
        }

        mod checks {
            use super::*;

            fn check_locations(paths: &TestPaths, assignments: &str) -> Option<String> {
                run(paths, &format!("{assignments}\ncheck_binary_locations"))
            }

            #[test]
            fn accept_readable_files_of_the_installed_components() {
                let paths = TestPaths::new(test_dir!());
                let signer = paths.provided_binary("mithril-signer", "true");
                let dmq = paths.provided_binary("dmq-node", "true");

                let Some(output) = check_locations(
                    &paths,
                    &format!(
                        "SIGNER_BINARY_LOCATION={}\nDMQ_BINARY_LOCATION={}",
                        shell_quote(&signer.display().to_string()),
                        shell_quote(&dmq.display().to_string())
                    ),
                ) else {
                    return;
                };

                assert_eq!("exit=0\n", output);
            }

            #[test]
            fn reject_a_missing_path_or_a_directory() {
                let paths = TestPaths::new(test_dir!());
                let missing = paths.dir.join("missing");

                for path in [&missing, &paths.dir] {
                    let Some(output) = check_locations(
                        &paths,
                        &format!(
                            "DMQ_BINARY_LOCATION={}",
                            shell_quote(&path.display().to_string())
                        ),
                    ) else {
                        return;
                    };

                    assert_eq!(
                        format!(
                            "[mithril-signer-setup] Error: --dmq-binary-location: '{}' is not a \
                             file\nexit=1\n",
                            path.display()
                        ),
                        output
                    );
                }
            }

            #[test]
            fn reject_an_unreadable_file() {
                let is_root = Command::new("id")
                    .arg("-u")
                    .output()
                    .is_ok_and(|output| output.stdout == b"0\n");
                if is_root {
                    // root reads any file
                    return;
                }
                let paths = TestPaths::new(test_dir!());
                let signer = paths.provided_binary("mithril-signer", "true");
                std::fs::set_permissions(&signer, std::fs::Permissions::from_mode(0o000)).unwrap();

                let Some(output) = check_locations(
                    &paths,
                    &format!(
                        "SIGNER_BINARY_LOCATION={}",
                        shell_quote(&signer.display().to_string())
                    ),
                ) else {
                    return;
                };

                assert_eq!(
                    format!(
                        "[mithril-signer-setup] Error: --mithril-signer-binary-location: '{}' is \
                         not readable\nexit=1\n",
                        signer.display()
                    ),
                    output
                );
            }

            #[test]
            fn the_download_tools_are_required_only_for_a_downloaded_component() {
                let paths = TestPaths::new(test_dir!());
                // `jq`, `install` and `systemctl` are found as functions, the download tools,
                // stubbed by `run`, are not found at all
                let requirements = "unset -f curl sh\njq() { :; }\ninstall() { :; }\nPATH=/nonexistent\n\
                                    check_requirements";

                for (locations, expected) in [
                    (
                        "SIGNER_BINARY_LOCATION=/s\nDMQ_BINARY_LOCATION=/d",
                        "exit=0\n",
                    ),
                    (
                        "SIGNER_BINARY_LOCATION=/s",
                        "[mithril-signer-setup] Error: 'curl' is required, but it is not found in \
                         the PATH\nexit=1\n",
                    ),
                    (
                        "DMQ_BINARY_LOCATION=/d",
                        "[mithril-signer-setup] Error: 'curl' is required, but it is not found in \
                         the PATH\nexit=1\n",
                    ),
                ] {
                    let Some(output) = run(&paths, &format!("{locations}\n{requirements}")) else {
                        return;
                    };

                    assert_eq!(expected, output, "for {locations}");
                }
            }

            #[test]
            fn a_provided_dmq_node_is_not_limited_to_x86_64() {
                let paths = TestPaths::new(test_dir!());

                let Some(output) = run(
                    &paths,
                    "DMQ_BINARY_LOCATION=/d\nuname() { echo aarch64; }\ndmq_check_variables",
                ) else {
                    return;
                };

                assert_eq!("exit=0\n", output);
            }

            #[test]
            fn a_bad_location_fails_before_sudo_is_asked() {
                let paths = TestPaths::new(test_dir!());

                let Some(output) = run(
                    &paths,
                    "jq() { :; }\nuname() { echo x86_64; }\n\
                     main install --dmq-binary-location missing/dmq-node",
                ) else {
                    return;
                };

                assert!(
                    output.ends_with(&format!(
                        "[mithril-signer-setup] Error: --dmq-binary-location: \
                         '{}/missing/dmq-node' is not a file\nexit=1\n",
                        paths.dir.display()
                    )),
                    "{output}"
                );
                assert!(
                    !output.lines().any(|line| line.starts_with("sudo")),
                    "{output}"
                );
            }
        }

        mod install {
            use super::*;

            #[test]
            fn the_provided_signer_is_copied_verified_then_installed() {
                let paths = TestPaths::new(test_dir!());
                let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

                let Some(output) = run(
                    &paths,
                    &format!(
                        "SIGNER_BINARY_LOCATION={}\n\
                         signer_fetch_binary\nsigner_stop_service\nsigner_install_binary",
                        shell_quote(&signer.display().to_string())
                    ),
                ) else {
                    return;
                };

                assert_eq!(
                    format!(
                        "[mithril-signer-setup] Using the Mithril signer provided at {signer}\n\
                         [mithril-signer-setup] Version of the provided binary: mithril-signer 0.2.999\n\
                         systemctl is-active --quiet mithril-signer\n\
                         [mithril-signer-setup] Stopping the service mithril-signer\n\
                         sudo systemctl stop mithril-signer\n\
                         systemctl stop mithril-signer\n\
                         sudo install -m 0755 {work}/mithril-signer/mithril-signer \
                         {install}/mithril-signer\n\
                         [mithril-signer-setup] Installed {install}/mithril-signer\n\
                         exit=0\n",
                        signer = signer.display(),
                        work = paths.work_dir.display(),
                        install = paths.mithril_install_dir.display(),
                    ),
                    output
                );
                let installed = paths.mithril_install_dir.join("mithril-signer");
                assert_eq!(
                    std::fs::read(&signer).unwrap(),
                    std::fs::read(&installed).unwrap()
                );
                assert_eq!(
                    0o755,
                    std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777
                );
            }

            #[test]
            fn the_provided_dmq_node_is_copied_verified_then_installed() {
                let paths = TestPaths::new(test_dir!());
                let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");

                let Some(output) = run(
                    &paths,
                    &format!(
                        "DMQ_BINARY_LOCATION={}\n\
                         dmq_fetch_binary\ndmq_stop_service\ndmq_install_binary",
                        shell_quote(&dmq.display().to_string())
                    ),
                ) else {
                    return;
                };

                assert_eq!(
                    format!(
                        "[mithril-signer-setup] Using the DMQ node provided at {dmq}\n\
                         [mithril-signer-setup] Version of the provided binary: dmq-node version: 0.9.0.0\n\
                         systemctl is-active --quiet dmq-bp\n\
                         [mithril-signer-setup] Stopping the service dmq-bp\n\
                         sudo systemctl stop dmq-bp\n\
                         systemctl stop dmq-bp\n\
                         sudo install -m 0755 {work}/dmq-node/dmq-node {install}/dmq-node\n\
                         [mithril-signer-setup] Installed {install}/dmq-node\n\
                         exit=0\n",
                        dmq = dmq.display(),
                        work = paths.work_dir.display(),
                        install = paths.dmq_install_dir.display(),
                    ),
                    output
                );
                assert!(paths.dmq_install_dir.join("dmq-node").exists());
            }

            #[test]
            fn a_provided_binary_that_does_not_run_leaves_the_running_service_untouched() {
                let paths = TestPaths::new(test_dir!());
                let signer = paths.provided_binary("mithril-signer", "exit 1");
                let dmq = paths.provided_binary("dmq-node", "exit 1");

                for (assignment, function, message, installed) in [
                    (
                        format!("SIGNER_BINARY_LOCATION={}", signer.display()),
                        "signer_fetch_binary",
                        "The provided Mithril signer does not run on this host",
                        paths.mithril_install_dir.join("mithril-signer"),
                    ),
                    (
                        format!("DMQ_BINARY_LOCATION={}", dmq.display()),
                        "dmq_fetch_binary",
                        "The provided DMQ node does not run on this host",
                        paths.dmq_install_dir.join("dmq-node"),
                    ),
                ] {
                    let Some(output) = run(&paths, &format!("{assignment}\n{function}")) else {
                        return;
                    };

                    assert!(
                        output.ends_with(&format!(
                            "[mithril-signer-setup] Error: {message}\nexit=1\n"
                        )),
                        "{output}"
                    );
                    assert!(!output.contains("systemctl"), "{output}");
                    assert!(!installed.exists());
                }
            }

            #[test]
            fn a_failed_download_suggests_to_provide_the_binary() {
                let paths = TestPaths::new(test_dir!());

                for (function, message, installed) in [
                    (
                        "signer_fetch_binary",
                        "Could not download the Mithril signer: you can download or build it \
                         yourself, then provide it with --mithril-signer-binary-location <path>",
                        paths.mithril_install_dir.join("mithril-signer"),
                    ),
                    (
                        "dmq_fetch_binary",
                        "Could not download the DMQ node 0.8.0.0: you can download or build it \
                         yourself, then provide it with --dmq-binary-location <path>",
                        paths.dmq_install_dir.join("dmq-node"),
                    ),
                ] {
                    // `curl` is stubbed to fail by `run`
                    let Some(output) = run(&paths, function) else {
                        return;
                    };

                    assert!(
                        output.ends_with(&format!(
                            "[mithril-signer-setup] Error: {message}\nexit=1\n"
                        )),
                        "{output}"
                    );
                    assert!(!output.contains("systemctl"), "{output}");
                    assert!(!installed.exists());
                }
            }

            #[test]
            fn install_with_both_binaries_provided_downloads_nothing() {
                let paths = TestPaths::new(test_dir!());
                let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");
                let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");

                let Some(output) = run(
                    &paths,
                    &format!(
                        "SYSTEMD_UNITS_DIR={dir}\n\
                         jq() {{ echo '{{}}'; }}\n\
                         chown() {{ :; }}\n\
                         main install --mithril-signer-binary-location {signer} \
                         --dmq-binary-location={dmq}",
                        dir = shell_quote(&paths.dir.display().to_string()),
                        signer = shell_quote(&signer.display().to_string()),
                        dmq = shell_quote(&dmq.display().to_string()),
                    ),
                ) else {
                    return;
                };

                assert!(output.ends_with("exit=0\n"), "{output}");
                assert!(!output.contains("curl"), "{output}");
                assert!(!output.contains("Downloading"), "{output}");
                assert!(paths.mithril_install_dir.join("mithril-signer").exists());
                assert!(paths.dmq_install_dir.join("dmq-node").exists());
            }

            /// Run `main install` with the given commands first, both services active, the
            /// Mithril signer and the DMQ node provided by the given binaries
            fn install_with(
                paths: &TestPaths,
                commands: &str,
                signer: &Path,
                dmq: &Path,
            ) -> Option<String> {
                run(
                    paths,
                    &format!(
                        "SYSTEMD_UNITS_DIR={dir}\n\
                         jq() {{ echo '{{}}'; }}\n\
                         chown() {{ :; }}\n\
                         {commands}\n\
                         main install --mithril-signer-binary-location {signer} \
                         --dmq-binary-location {dmq}",
                        dir = shell_quote(&paths.dir.display().to_string()),
                        signer = shell_quote(&signer.display().to_string()),
                        dmq = shell_quote(&dmq.display().to_string()),
                    ),
                )
            }

            /// Assert that the install failed with the given message, before any service was
            /// stopped or any binary installed, the previous DMQ node kept
            fn assert_fails_with_the_services_untouched(
                paths: &TestPaths,
                output: &str,
                message: &str,
            ) {
                assert!(
                    output.ends_with(&format!(
                        "[mithril-signer-setup] Error: {message}\nexit=1\n"
                    )),
                    "{output}"
                );
                assert!(!output.contains("systemctl stop"), "{output}");
                assert!(!output.contains("install -m 0755"), "{output}");
                assert_eq!(
                    "previous",
                    std::fs::read_to_string(paths.dmq_install_dir.join("dmq-node")).unwrap()
                );
                assert!(!paths.mithril_install_dir.join("mithril-signer").exists());
            }

            #[test]
            fn a_failed_signer_leaves_the_running_dmq_node_untouched() {
                let paths = TestPaths::new(test_dir!());
                std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
                let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");
                let signer = paths.provided_binary("mithril-signer", "exit 1");

                let Some(output) = install_with(&paths, "", &signer, &dmq) else {
                    return;
                };

                assert_fails_with_the_services_untouched(
                    &paths,
                    &output,
                    "The provided Mithril signer does not run on this host",
                );
            }

            #[test]
            fn a_failed_signer_download_leaves_the_running_dmq_node_untouched() {
                let paths = TestPaths::new(test_dir!());
                std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
                let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");

                // `curl` is stubbed to fail by `run`
                let Some(output) = run(
                    &paths,
                    &format!(
                        "SYSTEMD_UNITS_DIR={dir}\n\
                         jq() {{ echo '{{}}'; }}\n\
                         chown() {{ :; }}\n\
                         main install --dmq-binary-location {dmq}",
                        dir = shell_quote(&paths.dir.display().to_string()),
                        dmq = shell_quote(&dmq.display().to_string()),
                    ),
                ) else {
                    return;
                };

                assert_fails_with_the_services_untouched(
                    &paths,
                    &output,
                    "Could not download the Mithril signer: you can download or build it \
                     yourself, then provide it with --mithril-signer-binary-location <path>",
                );
            }

            #[test]
            fn a_failed_dmq_node_leaves_the_running_services_untouched() {
                let paths = TestPaths::new(test_dir!());
                std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
                let dmq = paths.provided_binary("dmq-node", "exit 1");
                let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

                let Some(output) = install_with(&paths, "", &signer, &dmq) else {
                    return;
                };

                assert_fails_with_the_services_untouched(
                    &paths,
                    &output,
                    "The provided DMQ node does not run on this host",
                );
            }

            #[test]
            fn a_failed_rendering_of_the_dmq_files_leaves_the_running_services_untouched() {
                let paths = TestPaths::new(test_dir!());
                std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
                let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");
                let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

                let Some(output) = install_with(&paths, "jq() { return 1; }", &signer, &dmq) else {
                    return;
                };

                assert_fails_with_the_services_untouched(
                    &paths,
                    &output,
                    "Could not render the configuration of the DMQ node",
                );
            }

            #[test]
            fn install_checks_every_binary_then_stops_installs_and_starts_the_services() {
                let paths = TestPaths::new(test_dir!());
                let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");
                let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

                let Some(output) = install_with(&paths, "", &signer, &dmq) else {
                    return;
                };

                assert!(output.ends_with("exit=0\n"), "{output}");
                let steps: Vec<&str> = output
                    .lines()
                    .filter_map(|line| {
                        if line.contains("Version of the provided binary: dmq-node") {
                            Some("check dmq-node")
                        } else if line.contains("Version of the provided binary: mithril-signer") {
                            Some("check mithril-signer")
                        } else if line.contains("Wrote the env file ") {
                            Some("env file")
                        } else if line.starts_with("sudo systemctl stop ") {
                            Some(&line["sudo systemctl ".len()..])
                        } else if line.starts_with("sudo install -m 0755 ") {
                            line.rsplit('/').next()
                        } else if line.starts_with("sudo systemctl restart ")
                            || line == "sudo systemctl daemon-reload"
                        {
                            Some(&line["sudo systemctl ".len()..])
                        } else {
                            None
                        }
                    })
                    .collect();
                assert_eq!(
                    vec![
                        "check dmq-node",
                        "check mithril-signer",
                        "stop mithril-signer",
                        "stop dmq-bp",
                        "dmq-node",
                        "mithril-signer",
                        "env file",
                        "daemon-reload",
                        "restart dmq-bp",
                        "restart mithril-signer",
                    ],
                    steps
                );
            }
        }
    }

    #[cfg(unix)]
    mod privileges {
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        /// `systemctl` stub of an installed service: active and enabled
        const SYSTEMCTL_STUB: &str = "systemctl() { echo \"systemctl $*\"; }";

        /// Run the given commands in a subshell, after sourcing the script generated for
        /// [full_store] in the given directory, as a user with `sudo` stubbed, and return their
        /// output (standard and error) followed by their exit status, or `None` without bash
        fn run(dir: &Path, commands: &str) -> Option<String> {
            let script_path = write_script(dir, &script(&full_store()));
            run_sourced(
                &script_path,
                &format!(
                    "{SYSTEMCTL_STUB}\n\
                     status=0\n\
                     (\n{commands}\n) 2>&1 || status=$?\n\
                     echo \"exit=$status\""
                ),
            )
        }

        #[test]
        fn the_services_are_started_through_sudo() {
            let Some(output) = run(&test_dir!(), "signer_start_service\ndmq_start_service") else {
                return;
            };

            assert_eq!(
                "[mithril-signer-setup] Starting the service mithril-signer\n\
                 sudo systemctl enable mithril-signer\n\
                 systemctl enable mithril-signer\n\
                 sudo systemctl restart mithril-signer\n\
                 systemctl restart mithril-signer\n\
                 [mithril-signer-setup] Starting the service dmq-bp\n\
                 sudo systemctl enable dmq-bp\n\
                 systemctl enable dmq-bp\n\
                 sudo systemctl restart dmq-bp\n\
                 systemctl restart dmq-bp\n\
                 exit=0\n",
                output
            );
        }

        #[test]
        fn the_status_of_a_service_is_read_without_sudo() {
            let Some(output) = run(&test_dir!(), "signer_summary >/dev/null; dmq_summary") else {
                return;
            };

            assert!(
                output.contains("systemctl --no-pager status dmq-bp"),
                "{output}"
            );
            assert!(
                !output.lines().any(|line| line.starts_with("sudo")),
                "{output}"
            );
        }

        #[test]
        fn the_summary_lists_the_relays_and_the_steps_left_to_do() {
            let Some(output) = run(&test_dir!(), "dmq_summary") else {
                return;
            };

            assert!(
                output.contains(
                    "The DMQ node connects to the DMQ nodes of your relays: 192.168.1.30:6161"
                ),
                "{output}"
            );
            assert!(
                output.contains("- set up the DMQ node of each of your relays (192.168.1.30:6161)"),
                "{output}"
            );
            assert!(!output.contains("Warning"), "{output}");
        }

        #[test]
        fn the_summary_warns_first_when_the_dmq_node_has_no_peer() {
            let Some(output) = run(&test_dir!(), "DMQ_RELAY_PEERS=''\ndmq_summary") else {
                return;
            };

            let logs: Vec<&str> = output
                .lines()
                .filter(|line| line.starts_with("[mithril-signer-setup]"))
                .collect();
            assert_eq!(
                vec![
                    "[mithril-signer-setup] Warning: the DMQ node runs without any peer, so the signatures of the signer do not reach the DMQ network (they still reach the aggregator)",
                    "[mithril-signer-setup] Warning: set up the DMQ node of each of your relays, set them in DMQ_RELAY_PEERS at the top of this script and run it again",
                ],
                logs[..2]
            );
            assert!(!output.contains("connects to"), "{output}");
        }

        #[test]
        fn a_file_is_written_as_the_user_then_installed_through_sudo() {
            let dir = test_dir!();
            let work_dir = dir.join("work");
            std::fs::create_dir_all(&work_dir).unwrap();
            let path = dir.join("config.json");

            let Some(output) = run(
                &dir,
                &format!(
                    "WORK_DIR={}\nwrite_file {} '{{\"key\": \"it'\\''s\"}}'",
                    shell_quote(&work_dir.display().to_string()),
                    shell_quote(&path.display().to_string())
                ),
            ) else {
                return;
            };

            let lines: Vec<&str> = output.lines().collect();
            assert_eq!(3, lines.len(), "{output}");
            assert!(
                lines[0].starts_with(&format!("sudo install -m 0644 {}/", work_dir.display()))
                    && lines[0].ends_with(&format!(" {}.tmp", path.display())),
                "{output}"
            );
            assert_eq!(
                format!("sudo mv -f {path}.tmp {path}", path = path.display()),
                lines[1]
            );
            assert_eq!("exit=0", lines[2]);
            assert_eq!(
                "{\"key\": \"it's\"}\n",
                std::fs::read_to_string(&path).unwrap()
            );
            assert_eq!(
                0o644,
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777
            );
            assert_eq!(
                0,
                std::fs::read_dir(&work_dir).unwrap().count(),
                "the temporary file must be removed"
            );
        }

        #[test]
        fn nothing_runs_through_sudo_when_the_script_runs_as_root() {
            let dir = test_dir!();
            std::fs::write(dir.join("mithril-signer.service"), "[Unit]\n").unwrap();

            let Some(output) = run(
                &dir,
                &format!(
                    "is_root() {{ return 0; }}\n\
                     SYSTEMD_UNITS_DIR={}\n\
                     main uninstall",
                    shell_quote(&dir.display().to_string())
                ),
            ) else {
                return;
            };

            assert!(output.contains("systemctl stop mithril-signer"), "{output}");
            assert!(
                !output.lines().any(|line| line.starts_with("sudo")),
                "{output}"
            );
            assert!(output.ends_with("exit=0\n"), "{output}");
            assert!(!dir.join("mithril-signer.service").exists());
        }

        #[test]
        fn check_privileges_fails_without_sudo() {
            let Some(output) = run(
                &test_dir!(),
                "unset -f sudo\nPATH=/nonexistent\ncheck_privileges",
            ) else {
                return;
            };

            assert_eq!(
                "[mithril-signer-setup] Error: 'sudo' is required to run the commands that change \
                 the system, or run this script as root\n\
                 exit=1\n",
                output
            );
        }

        #[test]
        fn check_privileges_fails_when_sudo_refuses() {
            let Some(output) = run(&test_dir!(), "sudo() { return 1; }\ncheck_privileges") else {
                return;
            };

            assert_eq!(
                "[mithril-signer-setup] Some commands change the system: they run as root through sudo\n\
                 [mithril-signer-setup] Error: sudo refused the commands that change the system\n\
                 exit=1\n",
                output
            );
        }

        #[test]
        fn install_checks_the_privileges_before_any_download() {
            let Some(output) = run(
                &test_dir!(),
                // The service user of the test store does not exist on the test host
                "id() { :; }\n\
                 uname() { echo x86_64; }\n\
                 curl() { echo \"curl $*\"; }\n\
                 sudo() { return 1; }\n\
                 main install",
            ) else {
                return;
            };

            assert!(
                output.contains("Error: sudo refused the commands that change the system"),
                "{output}"
            );
            assert!(!output.contains("curl"), "{output}");
            assert!(output.ends_with("exit=1\n"), "{output}");
        }
    }

    mod dmq {
        use super::*;

        /// Whether `jq` runs on this host, the DMQ node files are written with it
        fn has_jq() -> bool {
            Command::new("jq")
                .arg("--version")
                .output()
                .is_ok_and(|output| output.status.success())
        }

        /// Source the script generated for [full_store] in the given directory, with the DMQ
        /// node installed in that directory, then run the given commands in a subshell, and
        /// return their output (standard and error) followed by their exit status, or `None`
        /// without bash
        fn run_with_dmq(dir: &Path, commands: &str) -> Option<String> {
            let script_path = write_script(dir, &script(&full_store()));
            run_sourced(
                &script_path,
                &format!(
                    "DMQ_INSTALL_DIR={}\n\
                     uname() {{ echo x86_64; }}\n\
                     status=0\n\
                     (\n{commands}\n) 2>&1 || status=$?\n\
                     echo \"exit=$status\"",
                    shell_quote(&dir.display().to_string())
                ),
            )
        }

        mod files {
            use super::*;

            #[test]
            fn writes_the_configuration_of_the_dmq_node_of_a_block_producer() {
                if !has_jq() {
                    return;
                }
                let dir = test_dir!();

                let Some(output) = run_with_dmq(&dir, "dmq_render_config\ndmq_write_config") else {
                    return;
                };

                assert!(output.ends_with("exit=0\n"), "{output}");
                assert_eq!(
                    r#"{
  "NetworkMagic": 2147483649,
  "CardanoNetworkMagic": 1,
  "CardanoNodeSocket": "/cardano/ipc/node.socket",
  "ShelleyGenesisFile": "/cardano/config/shelley-genesis.json",
  "PeerSharing": false,
  "PeerSelectionCounters": true,
  "TraceOptions": {
    "": {
      "backends": [
        "Stdout MachineFormat",
        "PrometheusSimple suffix 127.0.0.1 12000"
      ],
      "severity": "Info"
    }
  }
}
"#,
                    std::fs::read_to_string(dir.join("config-bp.json")).unwrap()
                );
            }

            #[test]
            fn the_configuration_escapes_the_paths() {
                if !has_jq() {
                    return;
                }
                let dir = test_dir!();

                let Some(output) = run_with_dmq(
                    &dir,
                    r#"CARDANO_SHELLEY_GENESIS_FILE='/cardano/my "genesis".json'
dmq_render_config
dmq_write_config"#,
                ) else {
                    return;
                };

                assert!(output.ends_with("exit=0\n"), "{output}");
                let config = std::fs::read_to_string(dir.join("config-bp.json")).unwrap();
                assert!(
                    config.contains(r#""ShelleyGenesisFile": "/cardano/my \"genesis\".json","#),
                    "{config}"
                );
            }

            #[test]
            fn writes_a_topology_with_the_relay_as_the_only_peer() {
                if !has_jq() {
                    return;
                }
                let dir = test_dir!();

                let Some(output) = run_with_dmq(&dir, "dmq_render_topology\ndmq_write_topology")
                else {
                    return;
                };

                assert!(output.ends_with("exit=0\n"), "{output}");
                assert_eq!(
                    r#"{
  "bootstrapPeers": [],
  "localRoots": [
    {
      "accessPoints": [
        {
          "address": "192.168.1.30",
          "port": 6161,
          "valency": 1
        }
      ],
      "advertise": false,
      "trustable": false,
      "valency": 2
    }
  ],
  "peerSnapshotFile": null,
  "publicRoots": [
    {
      "accessPoints": [],
      "advertise": false
    }
  ]
}
"#,
                    std::fs::read_to_string(dir.join("topology-bp.json")).unwrap()
                );
            }

            #[test]
            fn the_topology_lists_every_relay_in_one_group() {
                if !has_jq() {
                    return;
                }
                let dir = test_dir!();

                let Some(output) = run_with_dmq(
                    &dir,
                    "DMQ_RELAY_PEERS='192.168.1.30:6161,relay2.example.com:6162'\n\
                     dmq_render_topology\n\
                     dmq_write_topology >/dev/null\n\
                     jq -c '.localRoots' \"$DMQ_INSTALL_DIR/topology-bp.json\"",
                ) else {
                    return;
                };

                assert_eq!(
                    concat!(
                        r#"[{"accessPoints":[{"address":"192.168.1.30","port":6161,"valency":1},"#,
                        r#"{"address":"relay2.example.com","port":6162,"valency":1}],"#,
                        r#""advertise":false,"trustable":false,"valency":2}]"#,
                        "\nexit=0\n"
                    ),
                    output
                );
            }

            #[test]
            fn the_topology_has_no_local_root_without_relay_peers() {
                if !has_jq() {
                    return;
                }
                let dir = test_dir!();

                let Some(output) = run_with_dmq(
                    &dir,
                    "DMQ_RELAY_PEERS=''\n\
                     dmq_render_topology\n\
                     dmq_write_topology >/dev/null\n\
                     jq -c '.localRoots' \"$DMQ_INSTALL_DIR/topology-bp.json\"",
                ) else {
                    return;
                };

                assert_eq!("[]\nexit=0\n", output);
            }
        }

        mod services {
            use super::*;

            /// Commands printing the units instead of writing them in the systemd directory
            const PRINT_UNITS: &str = "install_systemd_unit() { printf '%s\\n' \"$2\"; }";

            #[test]
            fn the_dmq_unit_runs_the_dmq_node_of_the_block_producer_as_the_service_user() {
                let dir = test_dir!();

                let Some(output) =
                    run_with_dmq(&dir, &format!("{PRINT_UNITS}\ndmq_install_service"))
                else {
                    return;
                };

                assert_eq!(
                    format!(
                        "[Unit]\n\
                         Description=DMQ block-producer service\n\
                         StartLimitIntervalSec=0\n\
                         \n\
                         [Service]\n\
                         Type=simple\n\
                         Restart=always\n\
                         RestartSec=60\n\
                         User=cardano\n\
                         ExecStart={dir}/dmq-node --configuration-file {dir}/config-bp.json \
                         --topology-file {dir}/topology-bp.json --local-socket /dmq/ipc/node.socket \
                         --host-addr 192.168.1.60 --port 6161\n\
                         \n\
                         [Install]\n\
                         WantedBy=multi-user.target\n\
                         exit=0\n",
                        dir = dir.display()
                    ),
                    output
                );
            }

            #[test]
            fn the_signer_gets_the_dmq_values() {
                let dir = test_dir!();

                let Some(output) = run_with_dmq(
                    &dir,
                    "signer_render_env_file\nprintf '%s\\n' \"$SIGNER_ENV_FILE\"",
                ) else {
                    return;
                };

                assert!(
                    output.contains(
                        "METRICS_SERVER_PORT=\"9090\"\n\
                         DMQ_NODE_SOCKET_PATH=\"/dmq/ipc/node.socket\"\n\
                         DMQ_NETWORK_MAGIC=\"2147483649\"\n"
                    ),
                    "{output}"
                );
            }
        }

        mod checks {
            use super::*;

            /// Run the checks of the DMQ node values after the given assignments, in the given
            /// test directory, and return their output followed by their exit status
            fn check(dir: &Path, assignments: &str) -> Option<String> {
                run_with_dmq(dir, &format!("{assignments}\ndmq_check_variables"))
            }

            fn assert_fails_with(dir: &Path, assignments: &str, message: &str) {
                let Some(output) = check(dir, assignments) else {
                    return;
                };

                assert_eq!(
                    format!("[mithril-signer-setup] Error: {message}\nexit=1\n"),
                    output,
                    "for {assignments}"
                );
            }

            #[test]
            fn accept_valid_values() {
                if let Some(output) = check(&test_dir!(), "") {
                    assert_eq!("exit=0\n", output);
                }
            }

            #[test]
            fn accept_several_relay_peers() {
                if let Some(output) = check(
                    &test_dir!(),
                    "DMQ_RELAY_PEERS='192.168.1.30:6161,relay2.example.com:6162'",
                ) {
                    assert_eq!("exit=0\n", output);
                }
            }

            #[test]
            fn accept_no_relay_peers() {
                // The relays may not be set up yet, the DMQ node then has no peer
                if let Some(output) = check(&test_dir!(), "DMQ_RELAY_PEERS=''") {
                    assert_eq!("exit=0\n", output);
                }
            }

            #[test]
            fn reject_a_whitespace_or_a_percent_in_a_value_of_the_unit() {
                let dir = test_dir!();
                assert_fails_with(
                    &dir,
                    "DMQ_NODE_SOCKET_PATH='/dmq/my ipc/node.socket'",
                    "The value of DMQ_NODE_SOCKET_PATH holds a whitespace or a '%': '/dmq/my ipc/node.socket'",
                );
                assert_fails_with(
                    &dir,
                    "DMQ_INSTALL_DIR='/opt/%h'",
                    "The value of DMQ_INSTALL_DIR holds a whitespace or a '%': '/opt/%h'",
                );
            }

            #[test]
            fn reject_a_value_that_is_not_a_number() {
                let dir = test_dir!();
                assert_fails_with(
                    &dir,
                    "DMQ_PORT='port'",
                    "DMQ_PORT must be a number, not 'port'",
                );
                assert_fails_with(
                    &dir,
                    "DMQ_NETWORK_MAGIC='-1'",
                    "DMQ_NETWORK_MAGIC must be a number, not '-1'",
                );
            }

            #[test]
            fn reject_relay_peers_that_are_not_a_list_of_host_port() {
                let dir = test_dir!();
                for peers in [
                    "192.168.1.30",
                    "192.168.1.30:6161,",
                    "192.168.1.30:6161, 192.168.1.31:6161",
                    "192.168.1.30:port",
                ] {
                    assert_fails_with(
                        &dir,
                        &format!("DMQ_RELAY_PEERS='{peers}'"),
                        &format!(
                            "DMQ_RELAY_PEERS must be a comma-separated list of host:port, such as '192.168.1.30:6161', not '{peers}'"
                        ),
                    );
                }
            }

            #[test]
            fn reject_a_host_other_than_x86_64() {
                let dir = test_dir!();
                assert_fails_with(
                    &dir,
                    "uname() { echo aarch64; }",
                    "The DMQ node is released for x86_64 only, not for aarch64: provide its binary \
                     with --dmq-binary-location",
                );
            }

            #[test]
            fn are_always_run_by_check_variables() {
                // The service user of the test store does not exist on the test host
                if let Some(output) = run_with_dmq(
                    &test_dir!(),
                    "id() { :; }\nDMQ_PORT='port'\ncheck_variables",
                ) {
                    assert_eq!(
                        "[mithril-signer-setup] Error: DMQ_PORT must be a number, not 'port'\nexit=1\n",
                        output
                    );
                }
            }

            /// Run `check_variables` on the script generated for [full_store], written in the
            /// given directory, on a x86_64 host where the service user exists, after the given
            /// assignments, as if edited at the top of the script
            fn check_generated_script(dir: &Path, assignments: &str) -> Option<String> {
                let script_path = write_script(dir, &script(&full_store()));

                run_sourced(
                    &script_path,
                    &format!(
                        "id() {{ :; }}\nuname() {{ echo x86_64; }}\n{assignments}\n\
                         status=0\n( check_variables ) 2>&1 || status=$?\necho \"exit=$status\""
                    ),
                )
            }

            #[test]
            fn pass_for_the_generated_script() {
                if let Some(output) = check_generated_script(&test_dir!(), "") {
                    assert_eq!("exit=0\n", output);
                }
            }

            #[test]
            fn pass_for_the_generated_script_without_relay_peers() {
                if let Some(output) = check_generated_script(&test_dir!(), "DMQ_RELAY_PEERS=''") {
                    assert_eq!("exit=0\n", output);
                }
            }

            #[test]
            fn fail_for_the_generated_script_with_a_dmq_value_emptied() {
                let dir = test_dir!();
                for name in ["DMQ_VERSION", "DMQ_HOST_ADDR", "NETWORK_MAGIC"] {
                    if let Some(output) = check_generated_script(&dir, &format!("{name}=''")) {
                        assert_eq!(
                            format!(
                                "[mithril-signer-setup] Error: {name} is required: set it at the top of the script\nexit=1\n"
                            ),
                            output
                        );
                    }
                }
            }
        }

        mod binary {
            use super::*;

            /// Commands building a release tarball of the DMQ node whose binary runs the given
            /// shell command, and stubbing `curl` to download it, and `systemctl` with an active
            /// DMQ node
            fn release_stubs(binary_command: &str) -> String {
                format!(
                    "WORK_DIR=\"$DMQ_INSTALL_DIR/work\"\n\
                     release=\"$DMQ_INSTALL_DIR/release\"\n\
                     mkdir -p \"$WORK_DIR\" \"$release/result/bin\"\n\
                     printf '#!/bin/sh\\n{binary_command}\\n' >\"$release/result/bin/dmq-node\"\n\
                     chmod +x \"$release/result/bin/dmq-node\"\n\
                     tar -czf \"$release/dmq-node-linux.tar.gz\" -C \"$release\" result\n\
                     curl() {{ echo \"curl $*\"; cp \"$release/dmq-node-linux.tar.gz\" \"${{@: -1}}\"; }}\n\
                     systemctl() {{ echo \"systemctl $*\"; }}\n"
                )
            }

            #[test]
            fn is_downloaded_and_verified_before_the_running_dmq_node_is_stopped() {
                let dir = test_dir!();

                let Some(output) = run_with_dmq(
                    &dir,
                    &format!(
                        "{}dmq_fetch_binary\ndmq_stop_service\ndmq_install_binary",
                        release_stubs("echo \"dmq-node version: 0.8.0.0\"")
                    ),
                ) else {
                    return;
                };

                assert_eq!(
                    format!(
                        "[mithril-signer-setup] Downloading the DMQ node 0.8.0.0\n\
                         curl --proto =https --tlsv1.2 --fail -sSL \
                         https://github.com/IntersectMBO/dmq-node/releases/download/0.8.0.0/dmq-node-linux.tar.gz \
                         -o {dir}/work/dmq-node/dmq-node.tar.gz\n\
                         [mithril-signer-setup] Version of the downloaded binary: dmq-node version: 0.8.0.0\n\
                         systemctl is-active --quiet dmq-bp\n\
                         [mithril-signer-setup] Stopping the service dmq-bp\n\
                         sudo systemctl stop dmq-bp\n\
                         systemctl stop dmq-bp\n\
                         sudo install -m 0755 {dir}/work/dmq-node/dmq-node {dir}/dmq-node\n\
                         [mithril-signer-setup] Installed {dir}/dmq-node\n\
                         exit=0\n",
                        dir = dir.display()
                    ),
                    output
                );
                assert!(dir.join("dmq-node").exists());
            }

            #[test]
            fn that_does_not_run_leaves_the_running_dmq_node_untouched() {
                let dir = test_dir!();

                let Some(output) = run_with_dmq(
                    &dir,
                    &format!("{}dmq_fetch_binary", release_stubs("exit 1")),
                ) else {
                    return;
                };

                assert!(
                    output.ends_with(
                        "[mithril-signer-setup] Error: The downloaded DMQ node does not run on this host\nexit=1\n"
                    ),
                    "{output}"
                );
                assert!(!output.contains("systemctl"), "{output}");
                assert!(!dir.join("dmq-node").exists());
            }
        }
    }

    mod systemd {
        use super::*;

        /// First lines of every env file
        const ENV_FILE_HEADER: &str = "# Written by mithril-signer-setup.sh, rewritten on each install: edit the values at the\n\
             # top of the script, then run it again\n";

        #[test]
        fn the_env_file_escapes_the_values_for_systemd() {
            let mut store = full_store();
            store.set(DB_DIRECTORY, "/cardano/my db", Origin::User);
            store.set(KES_SECRET_KEY_PATH, r"/keys/$HOME/kes\skey", Origin::User);
            store.set(
                AGGREGATOR_ENDPOINT,
                "https://aggregator.example.com/100%25#top",
                Origin::User,
            );
            store.set(
                OPERATIONAL_CERTIFICATE_PATH,
                r#"/keys/it's "the" `cert`"#,
                Origin::User,
            );
            let script_path = write_script(&test_dir!(), &script(&store));

            let output = run_sourced(
                &script_path,
                "env_file DB_DIRECTORY KES_SECRET_KEY_PATH AGGREGATOR_ENDPOINT \
                 OPERATIONAL_CERTIFICATE_PATH ERA_READER_ADAPTER_PARAMS RELAY_ENDPOINT",
            );

            if let Some(output) = output {
                assert_eq!(
                    format!(
                        "{ENV_FILE_HEADER}{}",
                        concat!(
                            "DB_DIRECTORY=\"/cardano/my db\"\n",
                            r#"KES_SECRET_KEY_PATH="/keys/\$HOME/kes\\skey""#,
                            "\n",
                            "AGGREGATOR_ENDPOINT=\"https://aggregator.example.com/100%25#top\"\n",
                            r#"OPERATIONAL_CERTIFICATE_PATH="/keys/it's \"the\" \`cert\`""#,
                            "\n",
                            r#"ERA_READER_ADAPTER_PARAMS="{\"address\":\"addr_test1era\",\"verification_key\":\"5b_era\"}""#,
                            "\n",
                        )
                    ),
                    output
                );
            }
        }

        #[test]
        fn the_env_file_holds_every_non_empty_value_passed_to_the_signer() {
            let mut store = full_store();
            store.unset(METRICS_SERVER_PORT);
            let script_path = write_script(&test_dir!(), &script(&store));

            let output = run_sourced(
                &script_path,
                "signer_render_env_file\nprintf '%s\\n' \"$SIGNER_ENV_FILE\"",
            );

            if let Some(output) = output {
                assert_eq!(
                    format!(
                        "{ENV_FILE_HEADER}{}",
                        concat!(
                            "CARDANO_NODE_SOCKET_PATH=\"/cardano/ipc/node.socket\"\n",
                            "DB_DIRECTORY=\"/cardano/db\"\n",
                            "NETWORK=\"preprod\"\n",
                            "NETWORK_MAGIC=\"1\"\n",
                            "CARDANO_CLI_PATH=\"cardano-cli\"\n",
                            "KES_SECRET_KEY_PATH=\"/cardano/keys/kes.skey\"\n",
                            "OPERATIONAL_CERTIFICATE_PATH=\"/cardano/keys/node.cert\"\n",
                            "AGGREGATOR_ENDPOINT=\"https://aggregator.release-preprod.api.mithril.network/aggregator\"\n",
                            "ERA_READER_ADAPTER_TYPE=\"cardano-chain\"\n",
                            r#"ERA_READER_ADAPTER_PARAMS="{\"address\":\"addr_test1era\",\"verification_key\":\"5b_era\"}""#,
                            "\n",
                            r#"PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG="{\"type\":\"cardano-chain\",\"address\":\"addr_test1pc\",\"verification_key\":\"5b_pc\"}""#,
                            "\n",
                            "DATA_STORES_DIRECTORY=\"/opt/mithril/stores\"\n",
                            "STORE_RETENTION_LIMIT=\"5\"\n",
                            "RUN_INTERVAL=\"60000\"\n",
                            "ENABLE_METRICS_SERVER=\"true\"\n",
                            "METRICS_SERVER_IP=\"0.0.0.0\"\n",
                            "DMQ_NODE_SOCKET_PATH=\"/dmq/ipc/node.socket\"\n",
                            "DMQ_NETWORK_MAGIC=\"2147483649\"\n",
                        )
                    ),
                    output
                );
            }
        }

        #[test]
        fn the_signer_unit_runs_the_signer_as_the_service_user_with_its_env_file() {
            let script_path = write_script(&test_dir!(), &script(&full_store()));

            // The unit is printed instead of being written in the systemd directory
            let output = run_sourced(
                &script_path,
                "install_systemd_unit() { printf '%s\\n' \"$2\"; }\nsigner_install_service",
            );

            if let Some(output) = output {
                assert_eq!(
                    concat!(
                        "[Unit]\n",
                        "Description=Mithril signer service\n",
                        "StartLimitIntervalSec=0\n",
                        "\n",
                        "[Service]\n",
                        "Type=simple\n",
                        "Restart=always\n",
                        "RestartSec=60\n",
                        "User=cardano\n",
                        "EnvironmentFile=/opt/mithril/mithril-signer.env\n",
                        "ExecStart=/opt/mithril/mithril-signer -vvv\n",
                        "\n",
                        "[Install]\n",
                        "WantedBy=multi-user.target\n",
                    ),
                    output
                );
            }
        }

        mod env_file_write {
            use super::*;

            /// Render then write the env file of [full_store] in the given directory, as the
            /// Mithril install directory, after the given commands, and return the output
            fn write_env_file(dir: &Path, commands: &str) -> Option<String> {
                let script_path = write_script(dir, &script(&full_store()));
                run_sourced(
                    &script_path,
                    &format!(
                        "MITHRIL_INSTALL_DIR={dir}\n\
                         {commands}\n\
                         signer_render_env_file\n\
                         signer_write_env_file",
                        dir = shell_quote(&dir.display().to_string())
                    ),
                )
            }

            fn env_file(dir: &Path) -> String {
                std::fs::read_to_string(dir.join("mithril-signer.env")).unwrap()
            }

            #[test]
            fn is_written_in_the_mithril_install_directory_through_sudo() {
                let dir = test_dir!();

                let Some(output) = write_env_file(&dir, "") else {
                    return;
                };

                let path = dir.join("mithril-signer.env");
                assert!(
                    output.lines().any(|line| line.starts_with("sudo install -m 0644 ")
                        && line.ends_with(&format!(" {}.tmp", path.display()))),
                    "{output}"
                );
                assert!(
                    output.ends_with(&format!(
                        "[mithril-signer-setup] Wrote the env file {}\n",
                        path.display()
                    )),
                    "{output}"
                );
                assert!(env_file(&dir).starts_with(ENV_FILE_HEADER));
                assert!(env_file(&dir).contains("DMQ_NODE_SOCKET_PATH=\"/dmq/ipc/node.socket\"\n"));
                assert!(!dir.join("mithril-signer.env.previous").exists());
            }

            #[test]
            fn keeps_a_previous_env_file_with_another_content() {
                let dir = test_dir!();
                let previous = "KES_SECRET_KEY_PATH=/keys/kes.skey\nCUSTOM=value\n";
                std::fs::write(dir.join("mithril-signer.env"), previous).unwrap();

                let Some(output) = write_env_file(&dir, "") else {
                    return;
                };

                assert!(
                    output.contains(&format!(
                        "[mithril-signer-setup] Kept the previous env file as {}/mithril-signer.env.previous",
                        dir.display()
                    )),
                    "{output}"
                );
                assert_eq!(
                    previous,
                    std::fs::read_to_string(dir.join("mithril-signer.env.previous")).unwrap()
                );
                assert!(env_file(&dir).starts_with(ENV_FILE_HEADER));
            }

            #[test]
            fn does_not_keep_a_previous_env_file_with_the_same_content() {
                let dir = test_dir!();
                write_env_file(&dir, "");

                let Some(output) = write_env_file(&dir, "") else {
                    return;
                };

                assert!(!output.contains("Kept the previous env file"), "{output}");
                assert!(!dir.join("mithril-signer.env.previous").exists());
            }
        }
    }
}
