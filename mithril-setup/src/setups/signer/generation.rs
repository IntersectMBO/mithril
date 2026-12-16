//! Generation of the setup script of the Mithril signer
//!
//! The script is a static template, [SIGNER_SETUP_TEMPLATE], whose only generated part is a
//! block of shell variables at its top: the values of the store, that the operator can review
//! and change before running the script.

use crate::generation::{GenerationError, ShellVariables, render, shell_quote};
use crate::schema::{FieldSpec, Presence};
use crate::setups::signer::{
    AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, DATA_STORES_DIRECTORY, DB_DIRECTORY,
    ENABLE_METRICS_SERVER, ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_TYPE, KES_SECRET_KEY_PATH,
    METRICS_SERVER_IP, METRICS_SERVER_PORT, MITHRIL_DISTRIBUTION, NETWORK, NETWORK_MAGIC,
    OPERATIONAL_CERTIFICATE_PATH, PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG, RELAY_ENDPOINT,
    RUN_INTERVAL, SERVICE_USER, STORE_RETENTION_LIMIT, signer_schema,
};
use crate::store::Store;

/// Name of the generated setup script
pub const SIGNER_SETUP_SCRIPT_NAME: &str = "mithril-signer-setup.sh";

/// Template of the setup script, with the `{{GENERATED_BY}}`, `{{VARIABLES}}` and
/// `{{REQUIRED_VARS}}` placeholders
const SIGNER_SETUP_TEMPLATE: &str = include_str!("mithril-signer-setup.sh");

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
];

/// Name of the array of the variables passed to the signer service
const SIGNER_ENV_VARS: &str = "SIGNER_ENV_VARS";

/// A variable of the generated block
enum Variable {
    /// The value of a store key, in a variable named after the key
    Key(&'static str),

    /// A value fixed by the generator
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
            Variable::Constant {
                name: "MITHRIL_INSTALL_DIR",
                value: "/opt/mithril",
                comment: None,
                passed_to_signer: false,
            },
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
];

/// Components installed by the script
const COMPONENTS_SECTION: (&str, &[Variable]) = (
    "Components",
    &[
        Variable::Constant {
            name: "INSTALL_SIGNER",
            value: "true",
            comment: None,
            passed_to_signer: false,
        },
        Variable::Constant {
            name: "INSTALL_DMQ",
            value: "false",
            comment: Some("the installation of the DMQ node is not supported yet"),
            passed_to_signer: false,
        },
    ],
);

/// Name of the shell variable holding the value of a store key
fn variable_name(key: &str) -> String {
    key.to_uppercase()
}

/// Generate the setup script of the Mithril signer from the values of the given store
///
/// Fails if a value required by the signer schema is not set.
pub fn signer_setup_script(store: &Store) -> Result<String, GenerationError> {
    render_signer_setup_script(
        store,
        &format!("mithril-setup {}", env!("CARGO_PKG_VERSION")),
    )
}

fn render_signer_setup_script(
    store: &Store,
    generated_by: &str,
) -> Result<String, GenerationError> {
    let schema = signer_schema();
    let mut variables = ShellVariables::new();
    let mut signer_env_vars = Vec::new();
    let mut required_vars = Vec::new();

    for (title, section) in SIGNER_SECTIONS.iter().chain([&COMPONENTS_SECTION]) {
        if *title == COMPONENTS_SECTION.0 {
            // The variables passed to the signer are all known once its sections are rendered
            variables
                .section("Variables passed to the signer service, when not empty")
                .array(SIGNER_ENV_VARS, &signer_env_vars);
        }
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

    let required_vars: Vec<String> = required_vars.iter().map(|name| shell_quote(name)).collect();
    render(
        SIGNER_SETUP_TEMPLATE,
        &[
            ("GENERATED_BY", generated_by.to_string()),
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use crate::setups::signer::{
        CARDANO_SHELLEY_GENESIS_FILE, DMQ_HOST_ADDR, DMQ_NETWORK_MAGIC, DMQ_NODE_SOCKET_PATH,
        DMQ_PORT, DMQ_RELAY_PEERS, DMQ_VERSION, INSTALL_DMQ,
    };
    use crate::store::Origin;
    use crate::test_dir;

    use super::*;

    const GENERATED_BY: &str = "mithril-setup TEST";

    /// Store keys used by the script only, not passed to the signer service
    const SCRIPT_KEYS: &[&str] = &[SERVICE_USER, MITHRIL_DISTRIBUTION];

    /// Store keys of the DMQ node, not generated yet (step B5 of the DMQ node setup)
    const NOT_GENERATED_DMQ_KEYS: &[&str] = &[
        INSTALL_DMQ,
        DMQ_VERSION,
        DMQ_NODE_SOCKET_PATH,
        DMQ_NETWORK_MAGIC,
        CARDANO_SHELLEY_GENESIS_FILE,
        DMQ_HOST_ADDR,
        DMQ_PORT,
        DMQ_RELAY_PEERS,
    ];

    /// Keys of the signer schema that the script is generated from
    fn generated_schema_keys() -> Vec<&'static str> {
        signer_schema()
            .iter()
            .map(|spec| spec.key)
            .filter(|key| !NOT_GENERATED_DMQ_KEYS.contains(key))
            .collect()
    }

    /// Expected script for [full_store], regenerated with `UPDATE_GOLDEN_FILES=1`
    const GOLDEN_SCRIPT_PATH: &str = "src/setups/signer/mithril-signer-setup.golden.sh";

    /// Store with every value of the signer schema set, but the optional relay endpoint
    fn full_store() -> Store {
        let mut store = Store::default();
        for (key, value) in [
            (SERVICE_USER, "cardano"),
            (MITHRIL_DISTRIBUTION, "latest"),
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
        ] {
            store.set(key, value, Origin::Guessed);
        }
        store
    }

    fn script(store: &Store) -> String {
        render_signer_setup_script(store, GENERATED_BY).unwrap()
    }

    /// Line of the script assigning the given variable
    fn assignment<'a>(script: &'a str, name: &str) -> Option<&'a str> {
        script.lines().find(|line| line.starts_with(&format!("{name}=")))
    }

    /// Names of the `SIGNER_ENV_VARS` array of the script
    fn signer_env_vars(script: &str) -> Vec<String> {
        let line = assignment(script, SIGNER_ENV_VARS).expect("SIGNER_ENV_VARS is not assigned");
        line.trim_start_matches("SIGNER_ENV_VARS=(")
            .trim_end_matches(')')
            .split_whitespace()
            .map(|name| name.trim_matches('\'').to_string())
            .collect()
    }

    /// Write the script in a test directory, and return its path
    fn write_script(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join(SIGNER_SETUP_SCRIPT_NAME);
        std::fs::write(&path, script).unwrap();
        path
    }

    /// Source the given script with bash, then run the given commands, and return their
    /// standard output, or `None` without bash
    fn run_sourced(script_path: &Path, commands: &str) -> Option<String> {
        let output = Command::new("bash")
            .arg("-c")
            .arg(format!("source \"$1\"\n{commands}"))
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
                .flat_map(|(_, variables)| variables.iter())
                .filter_map(|variable| match variable {
                    Variable::Key(key) => Some(*key),
                    Variable::Constant { .. } => None,
                })
                .collect();
            assert_eq!(generated_schema_keys(), section_keys);
        }

        #[test]
        fn every_key_of_the_signer_schema_is_either_passed_to_the_signer_or_used_by_the_script() {
            for key in generated_schema_keys() {
                assert!(
                    SIGNER_ENV_KEYS.contains(&key) != SCRIPT_KEYS.contains(&key),
                    "'{key}' must be in exactly one of SIGNER_ENV_KEYS and SCRIPT_KEYS"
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
                Some("MITHRIL_INSTALL_DIR='/opt/mithril'"),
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
        fn the_dmq_node_is_not_installed() {
            let script = script(&full_store());

            assert_eq!(
                Some("INSTALL_SIGNER='true'"),
                assignment(&script, "INSTALL_SIGNER")
            );
            assert!(
                assignment(&script, "INSTALL_DMQ")
                    .is_some_and(|line| line.starts_with("INSTALL_DMQ='false'"))
            );
        }

        #[test]
        fn the_required_values_and_the_constants_must_not_be_empty() {
            let script = script(&full_store());

            let line = assignment(&script, "REQUIRED_VARS").unwrap();
            for name in ["SERVICE_USER", "MITHRIL_INSTALL_DIR", "CARDANO_CLI_PATH", "NETWORK"] {
                assert!(
                    line.contains(&format!("'{name}'")),
                    "{name} must be required"
                );
            }
            assert!(
                !line.contains("'RELAY_ENDPOINT'"),
                "RELAY_ENDPOINT is optional"
            );
        }

        #[test]
        fn fails_when_a_required_value_is_not_set() {
            let mut store = full_store();
            store.unset(SERVICE_USER);

            assert_eq!(
                Err(GenerationError::MissingRequiredValue {
                    key: SERVICE_USER.to_string()
                }),
                render_signer_setup_script(&store, GENERATED_BY)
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
                render_signer_setup_script(&store, GENERATED_BY)
            );
        }

        #[test]
        fn the_public_script_is_generated_by_the_current_version() {
            let script = signer_setup_script(&full_store()).unwrap();

            assert!(script.contains(&format!(
                "# Generated by mithril-setup {}.",
                env!("CARGO_PKG_VERSION")
            )));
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

        /// Run `main` with the given arguments in a subshell, with `check_root` and `systemctl`
        /// stubbed and the systemd units in the given directory, and return its output (standard
        /// and error) followed by its exit status, or `None` without bash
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
                     check_root() {{ :; }}\n\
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
        fn uninstall_stops_and_disables_the_signer_then_removes_its_unit() {
            let dir = test_dir!();
            let script_path = write_script(&dir, &script(&full_store()));
            let unit_path = dir.join("mithril-signer.service");
            std::fs::write(&unit_path, "[Unit]\n").unwrap();

            let Some(output) = run_main(&script_path, &dir, ACTIVE_SERVICE, "uninstall") else {
                return;
            };

            assert_eq!(
                format!(
                    "systemctl is-active --quiet mithril-signer\n\
                     [mithril-signer-setup] Stopping the service mithril-signer\n\
                     systemctl stop mithril-signer\n\
                     systemctl is-enabled --quiet mithril-signer\n\
                     [mithril-signer-setup] Disabling the service mithril-signer\n\
                     systemctl disable mithril-signer\n\
                     [mithril-signer-setup] Removed the service {}\n\
                     systemctl daemon-reload\n\
                     [mithril-signer-setup] Uninstalled. Kept the binaries in /opt/mithril and the signer stores in /opt/mithril/stores\n\
                     exit=0\n",
                    unit_path.display()
                ),
                output
            );
            assert!(!unit_path.exists(), "the unit must be removed");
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

    mod systemd {
        use super::*;

        #[test]
        fn systemd_environment_escapes_the_values_for_systemd() {
            let mut store = full_store();
            store.set(DB_DIRECTORY, "/cardano/my db", Origin::User);
            store.set(KES_SECRET_KEY_PATH, r"/keys/$HOME/kes\skey", Origin::User);
            store.set(
                AGGREGATOR_ENDPOINT,
                "https://aggregator.example.com/100%25",
                Origin::User,
            );
            store.set(
                OPERATIONAL_CERTIFICATE_PATH,
                "/keys/it's.cert",
                Origin::User,
            );
            let script_path = write_script(&test_dir!(), &script(&store));

            let output = run_sourced(
                &script_path,
                "systemd_environment DB_DIRECTORY KES_SECRET_KEY_PATH AGGREGATOR_ENDPOINT \
                 OPERATIONAL_CERTIFICATE_PATH ERA_READER_ADAPTER_PARAMS RELAY_ENDPOINT",
            );

            if let Some(output) = output {
                assert_eq!(
                    concat!(
                        "Environment=\"DB_DIRECTORY=/cardano/my db\"\n",
                        r#"Environment="KES_SECRET_KEY_PATH=/keys/$HOME/kes\\skey""#,
                        "\n",
                        "Environment=\"AGGREGATOR_ENDPOINT=https://aggregator.example.com/100%%25\"\n",
                        "Environment=\"OPERATIONAL_CERTIFICATE_PATH=/keys/it's.cert\"\n",
                        r#"Environment="ERA_READER_ADAPTER_PARAMS={\"address\":\"addr_test1era\",\"verification_key\":\"5b_era\"}""#,
                        "\n",
                    ),
                    output
                );
            }
        }

        #[test]
        fn the_signer_unit_runs_the_signer_as_the_service_user_with_its_environment() {
            let mut store = full_store();
            store.unset(METRICS_SERVER_PORT);
            let script_path = write_script(&test_dir!(), &script(&store));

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
                        "Environment=\"CARDANO_NODE_SOCKET_PATH=/cardano/ipc/node.socket\"\n",
                        "Environment=\"DB_DIRECTORY=/cardano/db\"\n",
                        "Environment=\"NETWORK=preprod\"\n",
                        "Environment=\"NETWORK_MAGIC=1\"\n",
                        "Environment=\"CARDANO_CLI_PATH=cardano-cli\"\n",
                        "Environment=\"KES_SECRET_KEY_PATH=/cardano/keys/kes.skey\"\n",
                        "Environment=\"OPERATIONAL_CERTIFICATE_PATH=/cardano/keys/node.cert\"\n",
                        "Environment=\"AGGREGATOR_ENDPOINT=https://aggregator.release-preprod.api.mithril.network/aggregator\"\n",
                        "Environment=\"ERA_READER_ADAPTER_TYPE=cardano-chain\"\n",
                        r#"Environment="ERA_READER_ADAPTER_PARAMS={\"address\":\"addr_test1era\",\"verification_key\":\"5b_era\"}""#,
                        "\n",
                        r#"Environment="PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG={\"type\":\"cardano-chain\",\"address\":\"addr_test1pc\",\"verification_key\":\"5b_pc\"}""#,
                        "\n",
                        "Environment=\"DATA_STORES_DIRECTORY=/opt/mithril/stores\"\n",
                        "Environment=\"STORE_RETENTION_LIMIT=5\"\n",
                        "Environment=\"RUN_INTERVAL=60000\"\n",
                        "Environment=\"ENABLE_METRICS_SERVER=true\"\n",
                        "Environment=\"METRICS_SERVER_IP=0.0.0.0\"\n",
                        "ExecStart=/opt/mithril/mithril-signer -vvv\n",
                        "\n",
                        "[Install]\n",
                        "WantedBy=multi-user.target\n",
                    ),
                    output
                );
            }
        }
    }
}
