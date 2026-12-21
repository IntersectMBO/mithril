//! Configuration values expected by the Mithril signer setup

use crate::rules::{
    FieldRule, absolute_path, host_port_list, http_url, integer_between, ip_address, json_object,
    no_whitespace, one_of, valid_path,
};
use crate::schema::{FieldSpec, Presence};

/// Key of the user running the Cardano node, the signer service runs as this user
pub const SERVICE_USER: &str = "service_user";

/// Key of the distribution of the Mithril binaries to install
pub const MITHRIL_DISTRIBUTION: &str = "mithril_distribution";

/// Key of the directory where the Mithril signer binary is installed
pub const MITHRIL_INSTALL_DIR: &str = "mithril_install_dir";

/// Key of the Cardano node socket path
pub const CARDANO_NODE_SOCKET_PATH: &str = "cardano_node_socket_path";

/// Key of the Cardano node database directory
pub const DB_DIRECTORY: &str = "db_directory";

/// Key of the Cardano network name
pub const NETWORK: &str = "network";

/// Key of the Cardano network magic
pub const NETWORK_MAGIC: &str = "network_magic";

/// Key of the Cardano KES secret key path
pub const KES_SECRET_KEY_PATH: &str = "kes_secret_key_path";

/// Key of the Cardano operational certificate path
pub const OPERATIONAL_CERTIFICATE_PATH: &str = "operational_certificate_path";

/// Key of the Mithril aggregator endpoint
pub const AGGREGATOR_ENDPOINT: &str = "aggregator_endpoint";

/// Key of the Mithril relay endpoint
pub const RELAY_ENDPOINT: &str = "relay_endpoint";

/// Key of the era reader adapter type
pub const ERA_READER_ADAPTER_TYPE: &str = "era_reader_adapter_type";

/// Key of the era reader adapter parameters
pub const ERA_READER_ADAPTER_PARAMS: &str = "era_reader_adapter_params";

/// Key of the protocol configuration reader adapter configuration
pub const PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG: &str =
    "protocol_configuration_reader_adapter_config";

/// Key of the signer data stores directory
pub const DATA_STORES_DIRECTORY: &str = "data_stores_directory";

/// Key of the signer store retention limit
pub const STORE_RETENTION_LIMIT: &str = "store_retention_limit";

/// Key of the signer run interval
pub const RUN_INTERVAL: &str = "run_interval";

/// Key of the signer metrics server activation
pub const ENABLE_METRICS_SERVER: &str = "enable_metrics_server";

/// Key of the signer metrics server IP
pub const METRICS_SERVER_IP: &str = "metrics_server_ip";

/// Key of the signer metrics server port
pub const METRICS_SERVER_PORT: &str = "metrics_server_port";

/// Key of the installation of the DMQ node beside the block producer
pub const INSTALL_DMQ: &str = "install_dmq";

/// Key of the version of the DMQ node to install
pub const DMQ_VERSION: &str = "dmq_version";

/// Key of the directory where the DMQ node binary and its files are installed
pub const DMQ_INSTALL_DIR: &str = "dmq_install_dir";

/// Key of the DMQ node socket path, read by the signer
pub const DMQ_NODE_SOCKET_PATH: &str = "dmq_node_socket_path";

/// Key of the DMQ network magic
pub const DMQ_NETWORK_MAGIC: &str = "dmq_network_magic";

/// Key of the Shelley genesis file of the Cardano node, read by the DMQ node
pub const CARDANO_SHELLEY_GENESIS_FILE: &str = "cardano_shelley_genesis_file";

/// Key of the address the DMQ node listens on
pub const DMQ_HOST_ADDR: &str = "dmq_host_addr";

/// Key of the port the DMQ node listens on
pub const DMQ_PORT: &str = "dmq_port";

/// Port a DMQ node listens on by default, the one of the manual
pub const DEFAULT_DMQ_PORT: &str = "6161";

/// Key of the DMQ nodes of the relays of the block producer, its peers
pub const DMQ_RELAY_PEERS: &str = "dmq_relay_peers";

/// Names of the Cardano networks, as discovered and as expected by the Mithril signer
const NETWORK_NAMES: &[&str] = &["mainnet", "preprod", "preview", "devnet", "private"];

/// Types of the era reader adapter expected by the Mithril signer
// `dummy` is left out, it is for tests only
const ERA_READER_ADAPTER_TYPES: &[&str] =
    &["cardano-chain", "file", "bootstrap", "bootstrap-latest"];

/// Values of a boolean setting
const BOOLEAN_VALUES: &[&str] = &["true", "false"];

/// Rules of a path in the generated configuration
fn path_rules() -> Vec<FieldRule> {
    vec![valid_path(), absolute_path(), no_whitespace()]
}

/// Rules of an endpoint in the generated configuration
fn endpoint_rules() -> Vec<FieldRule> {
    vec![http_url(), no_whitespace()]
}

/// Configuration values expected to setup a Mithril signer
pub fn signer_schema() -> Vec<FieldSpec> {
    vec![
        // Installation
        FieldSpec {
            key: SERVICE_USER,
            label: "Service user",
            description: "User running the Cardano node, the signer service runs as this user to read its socket and keys",
            presence: Presence::Required,
            rules: vec![no_whitespace()],
            default: None,
        },
        FieldSpec {
            key: MITHRIL_DISTRIBUTION,
            label: "Mithril distribution",
            description: "Distribution of the Mithril signer to install: latest, unstable or a distribution version such as 2617.0",
            presence: Presence::Required,
            rules: vec![no_whitespace()],
            default: Some("latest"),
        },
        FieldSpec {
            key: MITHRIL_INSTALL_DIR,
            label: "Mithril install directory",
            description: "Directory where the signer binary is installed",
            presence: Presence::Required,
            rules: path_rules(),
            default: Some("/opt/mithril"),
        },
        // Cardano node
        FieldSpec {
            key: CARDANO_NODE_SOCKET_PATH,
            label: "Cardano node socket path",
            description: "Path of the IPC socket of the Cardano node",
            presence: Presence::Required,
            rules: path_rules(),
            default: None,
        },
        FieldSpec {
            key: DB_DIRECTORY,
            label: "DB directory",
            description: "Directory of the Cardano node database",
            presence: Presence::Required,
            rules: path_rules(),
            default: None,
        },
        FieldSpec {
            key: NETWORK,
            label: "Network",
            description: "Name of the Cardano network: mainnet, preprod, preview, devnet or private",
            presence: Presence::Required,
            rules: vec![one_of(NETWORK_NAMES)],
            default: None,
        },
        FieldSpec {
            key: NETWORK_MAGIC,
            label: "Network magic",
            description: "Magic number of the Cardano network, for the devnet and private networks",
            presence: Presence::Optional,
            rules: vec![integer_between(0, u64::MAX)],
            default: None,
        },
        FieldSpec {
            key: KES_SECRET_KEY_PATH,
            label: "KES secret key path",
            description: "Path of the Cardano KES secret key file of the pool",
            presence: Presence::Required,
            rules: path_rules(),
            default: None,
        },
        FieldSpec {
            key: OPERATIONAL_CERTIFICATE_PATH,
            label: "Operational certificate path",
            description: "Path of the Cardano operational certificate file of the pool",
            presence: Presence::Required,
            rules: path_rules(),
            default: None,
        },
        // Mithril network
        FieldSpec {
            key: AGGREGATOR_ENDPOINT,
            label: "Aggregator endpoint",
            description: "Endpoint of the Mithril aggregator of the network",
            presence: Presence::Required,
            rules: endpoint_rules(),
            default: None,
        },
        FieldSpec {
            key: RELAY_ENDPOINT,
            label: "Relay endpoint",
            description: "Endpoint of the Mithril relay sending the signatures to the aggregator",
            presence: Presence::Optional,
            rules: endpoint_rules(),
            default: None,
        },
        FieldSpec {
            key: ERA_READER_ADAPTER_TYPE,
            label: "Era reader adapter type",
            description: "Type of the era reader adapter: cardano-chain, file, bootstrap or bootstrap-latest",
            presence: Presence::Required,
            rules: vec![one_of(ERA_READER_ADAPTER_TYPES)],
            default: None,
        },
        FieldSpec {
            key: ERA_READER_ADAPTER_PARAMS,
            label: "Era reader adapter params",
            description: "Parameters of the era reader adapter, as a JSON object",
            presence: Presence::Optional,
            rules: vec![json_object()],
            default: None,
        },
        FieldSpec {
            key: PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
            label: "Protocol config reader",
            description: "Configuration of the protocol configuration reader adapter, as a JSON object",
            presence: Presence::Optional,
            rules: vec![json_object()],
            default: None,
        },
        // Mithril signer
        FieldSpec {
            key: DATA_STORES_DIRECTORY,
            label: "Data stores directory",
            description: "Directory where the signer stores its data",
            presence: Presence::Required,
            rules: path_rules(),
            default: Some("/opt/mithril/stores"),
        },
        FieldSpec {
            key: STORE_RETENTION_LIMIT,
            label: "Store retention limit",
            description: "Maximum number of records kept in the signer stores, no limit if unset",
            presence: Presence::Optional,
            rules: vec![integer_between(1, u64::MAX)],
            default: None,
        },
        FieldSpec {
            key: RUN_INTERVAL,
            label: "Run interval (ms)",
            description: "Interval between two runtime cycles of the signer, in milliseconds",
            presence: Presence::Required,
            rules: vec![integer_between(1, u64::MAX)],
            default: None,
        },
        FieldSpec {
            key: ENABLE_METRICS_SERVER,
            label: "Enable metrics server",
            description: "Whether the signer runs its metrics server (Prometheus endpoint on /metrics): true or false",
            presence: Presence::Required,
            rules: vec![one_of(BOOLEAN_VALUES)],
            default: Some("true"),
        },
        FieldSpec {
            key: METRICS_SERVER_IP,
            label: "Metrics server IP",
            description: "IP address the signer metrics server listens on, 0.0.0.0 if unset",
            presence: Presence::Optional,
            rules: vec![ip_address()],
            default: Some("0.0.0.0"),
        },
        FieldSpec {
            key: METRICS_SERVER_PORT,
            label: "Metrics server port",
            description: "Listening port of the signer metrics server, 9090 if unset",
            presence: Presence::Optional,
            rules: vec![integer_between(1, u16::MAX as u64)],
            default: None,
        },
        // DMQ node
        // Optional values but `install_dmq`: they are only required when the DMQ node is
        // installed, which the generated script checks
        FieldSpec {
            key: INSTALL_DMQ,
            label: "Install DMQ node",
            description: "Whether the setup installs a DMQ node beside the block producer, the signer then publishes its signatures to it: true or false",
            presence: Presence::Required,
            rules: vec![one_of(BOOLEAN_VALUES)],
            default: Some("true"),
        },
        FieldSpec {
            key: DMQ_VERSION,
            label: "DMQ node version",
            description: "Version of the DMQ node to install, a release of the dmq-node repository such as 0.8.0.0",
            presence: Presence::Optional,
            rules: vec![no_whitespace()],
            default: Some("0.8.0.0"),
        },
        FieldSpec {
            key: DMQ_INSTALL_DIR,
            label: "DMQ install directory",
            description: "Directory where the DMQ node binary and its configuration and topology files are installed",
            presence: Presence::Optional,
            rules: path_rules(),
            default: Some("/opt/dmq"),
        },
        FieldSpec {
            key: DMQ_NODE_SOCKET_PATH,
            label: "DMQ node socket path",
            description: "Path of the IPC socket of the DMQ node, read by the signer",
            presence: Presence::Optional,
            rules: path_rules(),
            default: Some("/dmq/ipc/node.socket"),
        },
        FieldSpec {
            key: DMQ_NETWORK_MAGIC,
            label: "DMQ network magic",
            description: "Magic number of the DMQ network",
            presence: Presence::Optional,
            rules: vec![integer_between(0, u64::MAX)],
            default: None,
        },
        FieldSpec {
            key: CARDANO_SHELLEY_GENESIS_FILE,
            label: "Shelley genesis file",
            description: "Path of the Shelley genesis file of the Cardano node, read by the DMQ node",
            presence: Presence::Optional,
            rules: path_rules(),
            default: None,
        },
        FieldSpec {
            key: DMQ_HOST_ADDR,
            label: "DMQ host address",
            description: "Internal IP address of the block producer, the DMQ node listens on it",
            presence: Presence::Optional,
            rules: vec![ip_address()],
            default: None,
        },
        FieldSpec {
            key: DMQ_PORT,
            label: "DMQ port",
            description: "Listening port of the DMQ node",
            presence: Presence::Optional,
            rules: vec![integer_between(1, u16::MAX as u64)],
            default: Some(DEFAULT_DMQ_PORT),
        },
        FieldSpec {
            key: DMQ_RELAY_PEERS,
            label: "DMQ relay peers",
            description: "DMQ nodes of the relays of the block producer, by internal address, as comma-separated host:port, e.g. 192.168.1.30:6161, empty when they are not set up yet: the DMQ node then has no peer",
            presence: Presence::Optional,
            rules: vec![host_port_list()],
            default: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use crate::schema::{FieldError, apply_defaults, check_store};
    use crate::store::{Entry, Origin, Store};

    use super::*;

    fn valid_store() -> Store {
        let mut store = Store::default();
        for (key, value) in [
            (SERVICE_USER, "cardano"),
            (MITHRIL_DISTRIBUTION, "latest"),
            (MITHRIL_INSTALL_DIR, "/opt/mithril"),
            (CARDANO_NODE_SOCKET_PATH, "/ipc/node.socket"),
            (DB_DIRECTORY, "/cardano/db"),
            (NETWORK, "preview"),
            (KES_SECRET_KEY_PATH, "/cardano/keys/kes.skey"),
            (OPERATIONAL_CERTIFICATE_PATH, "/cardano/keys/node.cert"),
            (
                AGGREGATOR_ENDPOINT,
                "https://aggregator.example.com/aggregator",
            ),
            (ERA_READER_ADAPTER_TYPE, "cardano-chain"),
            (ERA_READER_ADAPTER_PARAMS, r#"{"address": "addr_test1"}"#),
            (DATA_STORES_DIRECTORY, "/opt/mithril/stores"),
            (RUN_INTERVAL, "60000"),
            (ENABLE_METRICS_SERVER, "true"),
            (INSTALL_DMQ, "true"),
        ] {
            store.set(key, value, Origin::Guessed);
        }
        store
    }

    fn default_value(key: &str) -> Option<Entry> {
        apply_defaults(&signer_schema(), Store::default()).get(key).cloned()
    }

    fn default_entry(value: &str) -> Option<Entry> {
        Some(Entry {
            value: value.to_string(),
            origin: Origin::Default,
        })
    }

    #[test]
    fn accepts_a_valid_store() {
        assert_eq!(Ok(()), check_store(&signer_schema(), &valid_store()));
    }

    #[test]
    fn accepts_the_network_names_of_the_discovery() {
        for network in NETWORK_NAMES {
            let mut store = valid_store();
            store.set(NETWORK, network, Origin::Discovered);

            assert_eq!(Ok(()), check_store(&signer_schema(), &store), "{network}");
        }
    }

    #[test]
    fn accepts_the_era_reader_adapter_types_of_the_signer() {
        for adapter_type in ERA_READER_ADAPTER_TYPES {
            let mut store = valid_store();
            store.set(ERA_READER_ADAPTER_TYPE, adapter_type, Origin::User);

            assert_eq!(
                Ok(()),
                check_store(&signer_schema(), &store),
                "{adapter_type}"
            );
        }
    }

    #[test]
    fn service_user_is_required() {
        let mut store = valid_store();
        store.unset(SERVICE_USER);

        assert_eq!(
            Err(vec![FieldError::new(
                SERVICE_USER,
                "Service user is required"
            )]),
            check_store(&signer_schema(), &store)
        );
    }

    #[test]
    fn service_user_rejects_whitespace() {
        let mut store = valid_store();
        store.set(SERVICE_USER, "cardano node", Origin::User);

        assert_eq!(
            Err(vec![FieldError::new(
                SERVICE_USER,
                "'cardano node' contains whitespace"
            )]),
            check_store(&signer_schema(), &store)
        );
    }

    #[test]
    fn mithril_distribution_defaults_to_latest() {
        assert_eq!(default_entry("latest"), default_value(MITHRIL_DISTRIBUTION));
    }

    #[test]
    fn mithril_distribution_accepts_latest_unstable_and_distribution_versions() {
        for distribution in ["latest", "unstable", "2617.0", "2603.1-pre"] {
            let mut store = valid_store();
            store.set(MITHRIL_DISTRIBUTION, distribution, Origin::User);

            assert_eq!(
                Ok(()),
                check_store(&signer_schema(), &store),
                "{distribution}"
            );
        }
    }

    #[test]
    fn mithril_distribution_rejects_whitespace() {
        let mut store = valid_store();
        store.set(MITHRIL_DISTRIBUTION, "2617.0 ", Origin::User);

        assert_eq!(
            Err(vec![FieldError::new(
                MITHRIL_DISTRIBUTION,
                "'2617.0 ' contains whitespace"
            )]),
            check_store(&signer_schema(), &store)
        );
    }

    mod install_directories {
        use super::*;

        #[test]
        fn default_to_the_directories_of_the_manual() {
            assert_eq!(
                (default_entry("/opt/mithril"), default_entry("/opt/dmq")),
                (
                    default_value(MITHRIL_INSTALL_DIR),
                    default_value(DMQ_INSTALL_DIR)
                )
            );
        }

        #[test]
        fn mithril_install_dir_is_required() {
            let mut store = valid_store();
            store.unset(MITHRIL_INSTALL_DIR);

            assert_eq!(
                Err(vec![FieldError::new(
                    MITHRIL_INSTALL_DIR,
                    "Mithril install directory is required"
                )]),
                check_store(&signer_schema(), &store)
            );
        }

        #[test]
        fn dmq_install_dir_is_optional() {
            let store = valid_store();

            assert_eq!(None, store.get(DMQ_INSTALL_DIR));
            assert_eq!(Ok(()), check_store(&signer_schema(), &store));
        }

        #[test]
        fn accept_other_absolute_directories() {
            let mut store = valid_store();
            store.set(MITHRIL_INSTALL_DIR, "/srv/mithril", Origin::User);
            store.set(DMQ_INSTALL_DIR, "/srv/dmq", Origin::User);

            assert_eq!(Ok(()), check_store(&signer_schema(), &store));
        }

        #[test]
        fn reject_a_relative_directory_or_a_directory_with_a_whitespace() {
            for key in [MITHRIL_INSTALL_DIR, DMQ_INSTALL_DIR] {
                for value in ["opt/mithril", "/opt/my mithril"] {
                    let mut store = valid_store();
                    store.set(key, value, Origin::User);

                    assert!(
                        check_store(&signer_schema(), &store).is_err(),
                        "{key}={value} must be rejected"
                    );
                }
            }
        }

        #[test]
        fn are_in_the_installation_and_dmq_node_groups() {
            let keys: Vec<&str> = signer_schema().iter().map(|field| field.key).collect();
            let position = |key| keys.iter().position(|k| *k == key).unwrap();

            assert_eq!(
                position(MITHRIL_DISTRIBUTION) + 1,
                position(MITHRIL_INSTALL_DIR)
            );
            assert_eq!(position(DMQ_VERSION) + 1, position(DMQ_INSTALL_DIR));
        }
    }

    mod dmq_node {
        use super::*;

        /// Store with every value of the DMQ node set
        fn dmq_store() -> Store {
            let mut store = valid_store();
            for (key, value) in [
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
                (DMQ_RELAY_PEERS, "192.168.1.30:6161,192.168.1.31:6161"),
            ] {
                store.set(key, value, Origin::Guessed);
            }
            store
        }

        #[test]
        fn defaults_install_the_dmq_node_version_on_its_socket_and_port() {
            assert_eq!(
                (
                    default_entry("true"),
                    default_entry("0.8.0.0"),
                    default_entry("/dmq/ipc/node.socket"),
                    default_entry("6161"),
                ),
                (
                    default_value(INSTALL_DMQ),
                    default_value(DMQ_VERSION),
                    default_value(DMQ_NODE_SOCKET_PATH),
                    default_value(DMQ_PORT),
                )
            );
        }

        #[test]
        fn the_store_stays_valid_with_the_dmq_values_unset() {
            let store = valid_store();

            assert_eq!(None, store.get(DMQ_VERSION));
            assert_eq!(Ok(()), check_store(&signer_schema(), &store));
        }

        #[test]
        fn accepts_a_store_with_every_dmq_value_set() {
            assert_eq!(Ok(()), check_store(&signer_schema(), &dmq_store()));
        }

        #[test]
        fn install_dmq_is_required_and_a_boolean() {
            let mut store = valid_store();
            store.unset(INSTALL_DMQ);
            assert_eq!(
                Err(vec![FieldError::new(
                    INSTALL_DMQ,
                    "Install DMQ node is required"
                )]),
                check_store(&signer_schema(), &store)
            );

            store.set(INSTALL_DMQ, "false", Origin::User);
            assert_eq!(Ok(()), check_store(&signer_schema(), &store));

            store.set(INSTALL_DMQ, "yes", Origin::User);
            assert_eq!(
                Err(vec![FieldError::new(
                    INSTALL_DMQ,
                    "'yes' is not one of: true, false"
                )]),
                check_store(&signer_schema(), &store)
            );
        }

        #[test]
        fn rejects_invalid_dmq_values() {
            for (key, value) in [
                (DMQ_VERSION, "0.8.0.0 "),
                (DMQ_NODE_SOCKET_PATH, "dmq/node.socket"),
                (DMQ_NETWORK_MAGIC, "-1"),
                (CARDANO_SHELLEY_GENESIS_FILE, "shelley-genesis.json"),
                (DMQ_HOST_ADDR, "bp.example.com"),
                (DMQ_PORT, "0"),
                (DMQ_PORT, "65536"),
                (DMQ_RELAY_PEERS, "192.168.1.30"),
            ] {
                let mut store = dmq_store();
                store.set(key, value, Origin::User);

                assert!(
                    check_store(&signer_schema(), &store).is_err(),
                    "{key}={value} must be rejected"
                );
            }
        }

        #[test]
        fn dmq_relay_peers_accepts_one_and_several_peers() {
            for peers in ["192.168.1.30:6161", "192.168.1.30:6161,relay2.example.com:6162"] {
                let mut store = dmq_store();
                store.set(DMQ_RELAY_PEERS, peers, Origin::User);

                assert_eq!(Ok(()), check_store(&signer_schema(), &store), "{peers}");
            }
        }

        #[test]
        fn dmq_relay_peers_rejects_whitespace() {
            let mut store = dmq_store();
            store.set(
                DMQ_RELAY_PEERS,
                "192.168.1.30:6161, 192.168.1.31:6161",
                Origin::User,
            );

            assert_eq!(
                Err(vec![FieldError::new(
                    DMQ_RELAY_PEERS,
                    "'192.168.1.30:6161, 192.168.1.31:6161' is not a comma-separated list of host:port: ' 192.168.1.31' is not an IPv4 address or a DNS name"
                )]),
                check_store(&signer_schema(), &store)
            );
        }
    }

    #[test]
    fn a_path_can_fail_several_rules_at_once() {
        let mut store = valid_store();
        store.set(DB_DIRECTORY, "my db", Origin::User);

        assert_eq!(
            Err(vec![
                FieldError::new(DB_DIRECTORY, "'my db' is not an absolute path"),
                FieldError::new(DB_DIRECTORY, "'my db' contains whitespace"),
            ]),
            check_store(&signer_schema(), &store)
        );
    }
}
