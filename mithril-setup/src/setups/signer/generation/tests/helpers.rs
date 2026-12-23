//! Helpers shared by the tests of the signer setup script generation

pub(super) use std::path::{Path, PathBuf};
pub(super) use std::process::Command;

pub(super) use chrono::{DateTime, Timelike, Utc};

pub(super) use crate::generation::{GenerationError, shell_quote};
pub(super) use crate::setups::signer::*;
pub(super) use crate::store::{Origin, Store};
pub(super) use crate::test_dir;

pub(super) use super::super::setup_script::*;

pub(super) const GENERATED_BY: &str = "mithril-setup TEST";

/// Fixed generation date of the tests, so that the generated script does not change
pub(super) fn generated_at() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z").unwrap().to_utc()
}

/// Store keys used by the script only, not passed to the signer service
pub(super) const SCRIPT_KEYS: &[&str] = &[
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
pub(super) fn keys(variables: &[Variable]) -> Vec<&'static str> {
    variables
        .iter()
        .filter_map(|variable| match variable {
            Variable::Key(key) => Some(*key),
            Variable::Constant { .. } => None,
        })
        .collect()
}

/// Expected script for [full_store], regenerated with `UPDATE_GOLDEN_FILES=1`
pub(super) const GOLDEN_SCRIPT_PATH: &str =
    "src/setups/signer/generation/tests/mithril-signer-setup.golden.sh";

/// Store with every value of the signer schema set, but the optional relay endpoint, for a
/// block producer and its DMQ node
pub(super) fn full_store() -> Store {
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

pub(super) fn script(store: &Store) -> String {
    render_signer_setup_script(store, GENERATED_BY, generated_at()).unwrap()
}

/// Line of the script assigning the given variable
pub(super) fn assignment<'a>(script: &'a str, name: &str) -> Option<&'a str> {
    script.lines().find(|line| line.starts_with(&format!("{name}=")))
}

/// Names of the given array of the script
pub(super) fn array_items(script: &str, array: &str) -> Vec<String> {
    let line = assignment(script, array).unwrap_or_else(|| panic!("{array} is not assigned"));
    line.trim_start_matches(&format!("{array}=("))
        .trim_end_matches(')')
        .split_whitespace()
        .map(|name| name.trim_matches('\'').to_string())
        .collect()
}

/// Names of the `SIGNER_ENV_VARS` array of the script
pub(super) fn signer_env_vars(script: &str) -> Vec<String> {
    array_items(script, SIGNER_ENV_VARS)
}

/// Write the script in a test directory, and return its path
pub(super) fn write_script(dir: &Path, script: &str) -> PathBuf {
    let path = dir.join(SIGNER_SETUP_SCRIPT_NAME);
    std::fs::write(&path, script).unwrap();
    path
}

/// Commands run after sourcing the script: the script runs as a user whatever the user of
/// the tests, and `sudo` is stubbed so that the tests never raise their privileges: it
/// prints its command line, then runs the command (but for `sudo -v`)
pub(super) const AS_USER_WITH_SUDO_STUB: &str = "is_root() { return 1; }\n\
         sudo() { echo \"sudo $*\"; if [[ \"$1\" != '-v' ]]; then \"$@\"; fi; }\n";

/// Source the given script with bash, run as a user with `sudo` stubbed (see
/// [AS_USER_WITH_SUDO_STUB]), then run the given commands, and return their standard output,
/// or `None` without bash
pub(super) fn run_sourced(script_path: &Path, commands: &str) -> Option<String> {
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
