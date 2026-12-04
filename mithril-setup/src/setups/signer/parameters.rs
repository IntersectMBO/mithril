//! Parameters of the Mithril signer setup, read from the validated store

use crate::guessing::{CardanoNetwork, DmqNetwork, MithrilNetworks};
use crate::store::Store;

use super::schema::{
    AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, DATA_STORES_DIRECTORY, DB_DIRECTORY,
    ENABLE_METRICS_SERVER, ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_TYPE, KES_SECRET_KEY_PATH,
    METRICS_SERVER_IP, METRICS_SERVER_PORT, NETWORK, NETWORK_MAGIC, OPERATIONAL_CERTIFICATE_PATH,
    PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG, RELAY_ENDPOINT, RUN_INTERVAL,
    STORE_RETENTION_LIMIT,
};

/// Parameters of the Mithril signer setup, with the DMQ node of the block producer
///
/// The signer settings are the store values, the other values have no field yet and take a
/// default value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerSetupParameters {
    /// Cardano network
    pub network: CardanoNetwork,

    /// Magic number of the Cardano network, read by the signer on a private network only
    pub network_magic: Option<String>,

    /// Path of the IPC socket of the Cardano node
    pub cardano_node_socket_path: String,

    /// Directory of the Cardano node database
    pub db_directory: String,

    /// Path of the Cardano KES secret key file of the pool
    pub kes_secret_key_path: String,

    /// Path of the Cardano operational certificate file of the pool
    pub operational_certificate_path: String,

    /// Endpoint of the Mithril aggregator
    pub aggregator_endpoint: String,

    /// Endpoint of the Mithril relay
    pub relay_endpoint: Option<String>,

    /// Type of the era reader adapter
    pub era_reader_adapter_type: String,

    /// Parameters of the era reader adapter, as a JSON object
    pub era_reader_adapter_params: Option<String>,

    /// Configuration of the protocol configuration reader adapter, as a JSON object
    pub protocol_configuration_reader_adapter_config: Option<String>,

    /// Directory where the signer stores its data
    pub data_stores_directory: String,

    /// Maximum number of records kept in the signer stores
    pub store_retention_limit: Option<String>,

    /// Interval between two runtime cycles of the signer, in milliseconds
    pub run_interval: String,

    /// Whether the signer runs its metrics server: `true` or `false`
    pub enable_metrics_server: String,

    /// IP address the signer metrics server listens on
    pub metrics_server_ip: Option<String>,

    /// Listening port of the signer metrics server
    pub metrics_server_port: Option<String>,

    /// Path of the `cardano-cli` binary, required by the signer
    pub cardano_cli_path: String,

    /// User running the signer and the DMQ node, the Cardano node one since the signer reads its
    /// KES secret key
    pub service_user: String,

    /// Directory where the signer is installed
    pub install_directory: String,

    /// Distribution of the downloaded signer, ie: `latest`
    pub distribution: String,

    /// DMQ node of the block producer
    pub dmq_node: DmqNodeParameters,
}

/// Parameters of the DMQ node of the block producer, which has the DMQ node of the relay as its
/// only peer
///
/// They have no field yet and take a default value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DmqNodeParameters {
    /// DMQ network paired with the Cardano network
    pub network: DmqNetwork,

    /// Version of the downloaded DMQ node, ie: `0.7.0.0`
    pub version: String,

    /// Path of the IPC socket of the DMQ node, read by the signer
    pub socket_path: String,

    /// Path of the Shelley genesis file of the Cardano node
    pub shelley_genesis_file: String,

    /// Directory where the DMQ node is installed
    pub install_directory: String,

    /// Address the DMQ node listens on
    pub host_address: String,

    /// Port the DMQ node listens on
    pub port: u16,

    /// Internal address of the DMQ node of the relay
    pub relay_address: String,

    /// Port of the DMQ node of the relay
    pub relay_port: u16,
}

impl SignerSetupParameters {
    const DEFAULT_CARDANO_CLI_PATH: &str = "cardano-cli";
    const DEFAULT_SERVICE_USER: &str = "cardano";
    const DEFAULT_INSTALL_DIRECTORY: &str = "/opt/mithril";
    const DEFAULT_DISTRIBUTION: &str = "latest";

    /// Parameters read from the given validated store, the DMQ node version taken from the
    /// given Mithril networks
    ///
    /// Fails when a required value is unset, or on a private network: its DMQ network can't be
    /// deduced.
    pub fn from_store(store: &Store, networks: &MithrilNetworks) -> Result<Self, String> {
        let network_name = Self::required(store, NETWORK)?;
        let network = CardanoNetwork::from_name(&network_name).ok_or_else(|| {
            format!("The setup does not support the '{network_name}' network yet")
        })?;

        Ok(Self {
            network,
            network_magic: Self::optional(store, NETWORK_MAGIC),
            cardano_node_socket_path: Self::required(store, CARDANO_NODE_SOCKET_PATH)?,
            db_directory: Self::required(store, DB_DIRECTORY)?,
            kes_secret_key_path: Self::required(store, KES_SECRET_KEY_PATH)?,
            operational_certificate_path: Self::required(store, OPERATIONAL_CERTIFICATE_PATH)?,
            aggregator_endpoint: Self::required(store, AGGREGATOR_ENDPOINT)?,
            relay_endpoint: Self::optional(store, RELAY_ENDPOINT),
            era_reader_adapter_type: Self::required(store, ERA_READER_ADAPTER_TYPE)?,
            era_reader_adapter_params: Self::optional(store, ERA_READER_ADAPTER_PARAMS),
            protocol_configuration_reader_adapter_config: Self::optional(
                store,
                PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
            ),
            data_stores_directory: Self::required(store, DATA_STORES_DIRECTORY)?,
            store_retention_limit: Self::optional(store, STORE_RETENTION_LIMIT),
            run_interval: Self::required(store, RUN_INTERVAL)?,
            enable_metrics_server: Self::required(store, ENABLE_METRICS_SERVER)?,
            metrics_server_ip: Self::optional(store, METRICS_SERVER_IP),
            metrics_server_port: Self::optional(store, METRICS_SERVER_PORT),
            cardano_cli_path: Self::DEFAULT_CARDANO_CLI_PATH.to_string(),
            service_user: Self::DEFAULT_SERVICE_USER.to_string(),
            install_directory: Self::DEFAULT_INSTALL_DIRECTORY.to_string(),
            distribution: Self::DEFAULT_DISTRIBUTION.to_string(),
            dmq_node: DmqNodeParameters::for_network(network, networks)?,
        })
    }

    fn required(store: &Store, key: &str) -> Result<String, String> {
        Self::optional(store, key).ok_or_else(|| format!("No value for the required field '{key}'"))
    }

    fn optional(store: &Store, key: &str) -> Option<String> {
        store.get(key).map(|entry| entry.value.clone())
    }
}

impl DmqNodeParameters {
    const DEFAULT_SOCKET_PATH: &str = "/dmq/ipc/node.socket";
    const DEFAULT_SHELLEY_GENESIS_FILE: &str = "/cardano/config/shelley-genesis.json";
    const DEFAULT_INSTALL_DIRECTORY: &str = "/opt/dmq";
    const DEFAULT_HOST_ADDRESS: &str = "192.168.1.60";
    const DEFAULT_RELAY_ADDRESS: &str = "192.168.1.30";
    const DEFAULT_PORT: u16 = 6161;

    /// Default parameters on the given Cardano network, its DMQ node version taken from the
    /// given Mithril networks
    fn for_network(network: CardanoNetwork, networks: &MithrilNetworks) -> Result<Self, String> {
        let dmq_network = DmqNetwork::from_cardano_network(network).ok_or_else(|| {
            format!(
                "No DMQ network is paired with the '{}' network",
                network.name()
            )
        })?;
        let version = networks.dmq_minimum_version(network).ok_or_else(|| {
            format!(
                "No DMQ node version is known on the '{}' network",
                network.name()
            )
        })?;

        Ok(Self {
            network: dmq_network,
            version: version.to_string(),
            socket_path: Self::DEFAULT_SOCKET_PATH.to_string(),
            shelley_genesis_file: Self::DEFAULT_SHELLEY_GENESIS_FILE.to_string(),
            install_directory: Self::DEFAULT_INSTALL_DIRECTORY.to_string(),
            host_address: Self::DEFAULT_HOST_ADDRESS.to_string(),
            port: Self::DEFAULT_PORT,
            relay_address: Self::DEFAULT_RELAY_ADDRESS.to_string(),
            relay_port: Self::DEFAULT_PORT,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::store::Origin;

    use super::*;

    const NETWORKS_JSON: &str = r#"{
        "preprod": { "dmq-minimum-version": "0.6.0.0" },
        "preview": { "dmq-minimum-version": "0.7.0.0" }
    }"#;

    fn mithril_networks() -> MithrilNetworks {
        MithrilNetworks::parse(NETWORKS_JSON, &HashMap::new()).unwrap()
    }

    /// Store with the required values only
    fn required_values_store() -> Store {
        let mut store = Store::default();
        for (key, value) in [
            (NETWORK, "preview"),
            (CARDANO_NODE_SOCKET_PATH, "/ipc/node.socket"),
            (DB_DIRECTORY, "/cardano/db"),
            (KES_SECRET_KEY_PATH, "/cardano/keys/kes.skey"),
            (OPERATIONAL_CERTIFICATE_PATH, "/cardano/keys/node.cert"),
            (AGGREGATOR_ENDPOINT, "https://aggregator.example.com"),
            (ERA_READER_ADAPTER_TYPE, "cardano-chain"),
            (DATA_STORES_DIRECTORY, "/opt/mithril/stores"),
            (RUN_INTERVAL, "60000"),
            (ENABLE_METRICS_SERVER, "true"),
        ] {
            store.set(key, value, Origin::Guessed);
        }
        store
    }

    #[test]
    fn reads_the_signer_settings_from_the_store_with_the_defaults_of_the_other_values() {
        let parameters =
            SignerSetupParameters::from_store(&required_values_store(), &mithril_networks());

        assert_eq!(
            Ok(SignerSetupParameters {
                network: CardanoNetwork::Preview,
                network_magic: None,
                cardano_node_socket_path: "/ipc/node.socket".to_string(),
                db_directory: "/cardano/db".to_string(),
                kes_secret_key_path: "/cardano/keys/kes.skey".to_string(),
                operational_certificate_path: "/cardano/keys/node.cert".to_string(),
                aggregator_endpoint: "https://aggregator.example.com".to_string(),
                relay_endpoint: None,
                era_reader_adapter_type: "cardano-chain".to_string(),
                era_reader_adapter_params: None,
                protocol_configuration_reader_adapter_config: None,
                data_stores_directory: "/opt/mithril/stores".to_string(),
                store_retention_limit: None,
                run_interval: "60000".to_string(),
                enable_metrics_server: "true".to_string(),
                metrics_server_ip: None,
                metrics_server_port: None,
                cardano_cli_path: "cardano-cli".to_string(),
                service_user: "cardano".to_string(),
                install_directory: "/opt/mithril".to_string(),
                distribution: "latest".to_string(),
                dmq_node: DmqNodeParameters {
                    network: DmqNetwork::Preview,
                    version: "0.7.0.0".to_string(),
                    socket_path: "/dmq/ipc/node.socket".to_string(),
                    shelley_genesis_file: "/cardano/config/shelley-genesis.json".to_string(),
                    install_directory: "/opt/dmq".to_string(),
                    host_address: "192.168.1.60".to_string(),
                    port: 6161,
                    relay_address: "192.168.1.30".to_string(),
                    relay_port: 6161,
                },
            }),
            parameters
        );
    }

    #[test]
    fn reads_the_optional_signer_settings_set_in_the_store() {
        let mut store = required_values_store();
        for (key, value) in [
            (NETWORK_MAGIC, "2"),
            (RELAY_ENDPOINT, "http://relay.example.com:3132"),
            (ERA_READER_ADAPTER_PARAMS, r#"{"address": "addr_era"}"#),
            (
                PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
                r#"{"address": "addr_protocol"}"#,
            ),
            (STORE_RETENTION_LIMIT, "5"),
            (METRICS_SERVER_IP, "127.0.0.1"),
            (METRICS_SERVER_PORT, "9091"),
        ] {
            store.set(key, value, Origin::User);
        }

        let parameters = SignerSetupParameters::from_store(&store, &mithril_networks());

        let required_values_parameters =
            SignerSetupParameters::from_store(&required_values_store(), &mithril_networks())
                .unwrap();
        assert_eq!(
            Ok(SignerSetupParameters {
                network_magic: Some("2".to_string()),
                relay_endpoint: Some("http://relay.example.com:3132".to_string()),
                era_reader_adapter_params: Some(r#"{"address": "addr_era"}"#.to_string()),
                protocol_configuration_reader_adapter_config: Some(
                    r#"{"address": "addr_protocol"}"#.to_string()
                ),
                store_retention_limit: Some("5".to_string()),
                metrics_server_ip: Some("127.0.0.1".to_string()),
                metrics_server_port: Some("9091".to_string()),
                ..required_values_parameters
            }),
            parameters
        );
    }

    #[test]
    fn takes_the_dmq_network_and_node_version_of_the_cardano_network() {
        let mut store = required_values_store();
        store.set(NETWORK, "preprod", Origin::User);

        let parameters = SignerSetupParameters::from_store(&store, &mithril_networks()).unwrap();

        assert_eq!(
            (DmqNetwork::Preprod, "0.6.0.0"),
            (
                parameters.dmq_node.network,
                parameters.dmq_node.version.as_str()
            )
        );
    }

    #[test]
    fn fails_when_a_required_value_is_unset() {
        let mut store = required_values_store();
        store.unset(RUN_INTERVAL);

        assert_eq!(
            Err("No value for the required field 'run_interval'".to_string()),
            SignerSetupParameters::from_store(&store, &mithril_networks())
        );
    }

    #[test]
    fn fails_on_a_private_network() {
        let mut store = required_values_store();
        store.set(NETWORK, "private", Origin::User);
        store.set(NETWORK_MAGIC, "4", Origin::User);

        assert_eq!(
            Err("The setup does not support the 'private' network yet".to_string()),
            SignerSetupParameters::from_store(&store, &mithril_networks())
        );
    }

    #[test]
    fn fails_when_no_dmq_node_version_is_known_on_the_cardano_network() {
        let mut store = required_values_store();
        store.set(NETWORK, "devnet", Origin::User);

        assert_eq!(
            Err("No DMQ node version is known on the 'devnet' network".to_string()),
            SignerSetupParameters::from_store(&store, &mithril_networks())
        );
    }
}
