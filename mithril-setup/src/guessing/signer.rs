//! Guessing of the configuration values of a Mithril signer

use serde_json::json;

use crate::guessing::{CardanoNetwork, MithrilNetworks, ReaderAdapter, SignerRuntimeDefaults};

/// Configuration values of a Mithril signer guessed for a Cardano network
///
/// A value that can't be guessed is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerGuess {
    /// Endpoint of the aggregator of the Mithril network
    pub aggregator_endpoint: Option<String>,

    /// Type of the era reader adapter, ie: `cardano-chain`
    pub era_reader_adapter_type: Option<String>,

    /// Parameters of the era reader adapter, as a JSON object with its `address` and
    /// `verification_key`
    pub era_reader_adapter_params: Option<String>,

    /// Configuration of the protocol configuration reader adapter, as a JSON object with its
    /// `type`, `address` and `verification_key`
    pub protocol_configuration_reader_adapter_config: Option<String>,

    /// Directory of the signer stores
    pub data_stores_directory: String,

    /// Maximum number of epochs to keep in internal stores
    pub store_retention_limit: u64,

    /// Interval in milliseconds between two runtime cycles of the signer
    pub run_interval: u64,

    /// Whether the signer exposes its metrics server
    pub enable_metrics_server: bool,

    /// IP address the metrics server of the signer listens on
    pub metrics_server_ip: String,
}

/// Guesses the configuration values of a Mithril signer
pub trait SignerGuesser: Send + Sync {
    /// Guess the configuration values of a signer running on the given Cardano network
    fn guess(&self, network: CardanoNetwork) -> SignerGuess;
}

/// Guesses the configuration values of a Mithril signer from the known Mithril networks
///
/// The signer joins the first Mithril network running on its Cardano network.
pub struct MithrilNetworksSignerGuesser {
    mithril_networks: MithrilNetworks,
}

impl MithrilNetworksSignerGuesser {
    /// Create a guesser picking the Mithril network among the given ones
    pub fn new(mithril_networks: MithrilNetworks) -> Self {
        Self { mithril_networks }
    }

    /// Create a guesser picking the Mithril network among the ones embedded at build time
    pub fn embedded() -> Self {
        Self::new(MithrilNetworks::embedded())
    }
}

impl SignerGuesser for MithrilNetworksSignerGuesser {
    fn guess(&self, network: CardanoNetwork) -> SignerGuess {
        let defaults = SignerRuntimeDefaults::from_cardano_network(network);
        let mithril_network = self.mithril_networks.select(network, None);
        let era_reader = mithril_network.and_then(|network| network.era_reader.as_ref());
        let protocol_configuration_reader =
            mithril_network.and_then(|network| network.protocol_configuration_reader.as_ref());

        SignerGuess {
            aggregator_endpoint: mithril_network
                .and_then(|network| network.aggregator_endpoint.clone()),
            era_reader_adapter_type: era_reader.map(|reader| reader.adapter_type.clone()),
            era_reader_adapter_params: era_reader.map(era_reader_adapter_params),
            protocol_configuration_reader_adapter_config: protocol_configuration_reader
                .map(protocol_configuration_reader_adapter_config),
            data_stores_directory: defaults.data_stores_directory.to_string(),
            store_retention_limit: defaults.store_retention_limit,
            run_interval: defaults.run_interval,
            enable_metrics_server: defaults.enable_metrics_server,
            metrics_server_ip: defaults.metrics_server_ip.to_string(),
        }
    }
}

/// Parameters of the era reader adapter, as the signer expects them in
/// `ERA_READER_ADAPTER_PARAMS`
fn era_reader_adapter_params(reader: &ReaderAdapter) -> String {
    json!({
        "address": reader.address,
        "verification_key": reader.verification_key,
    })
    .to_string()
}

/// Configuration of the protocol configuration reader adapter, as the signer expects it in
/// `PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG`
fn protocol_configuration_reader_adapter_config(reader: &ReaderAdapter) -> String {
    json!({
        "type": reader.adapter_type,
        "address": reader.address,
        "verification_key": reader.verification_key,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::{Value, json};

    use crate::guessing::{ReaderConfiguration, ReadersConfiguration};

    use super::*;

    const NETWORKS_JSON: &str = r#"{
        "preview": {
            "mithril-networks": [
                {
                    "first-preview": {
                        "aggregators": [
                            { "url": "https://aggregator.first-preview.example.com/aggregator" },
                            { "url": "https://second-aggregator.example.com/aggregator" }
                        ],
                        "era-reader": { "adapter-type": "cardano-chain" },
                        "protocol-configuration-reader": { "adapter-type": "cardano-chain" }
                    }
                },
                {
                    "second-preview": {
                        "aggregators": [
                            { "url": "https://aggregator.second-preview.example.com/aggregator" }
                        ]
                    }
                }
            ]
        },
        "preprod": {
            "mithril-networks": [
                {
                    "first-preprod": {
                        "aggregators": [
                            { "url": "https://aggregator.first-preprod.example.com/aggregator" }
                        ]
                    }
                }
            ]
        }
    }"#;

    fn guesser() -> MithrilNetworksSignerGuesser {
        let readers_configuration = HashMap::from([(
            "first-preview".to_string(),
            ReadersConfiguration {
                era_reader: Some(ReaderConfiguration::from(("addr_test_era", "5b_era_vkey"))),
                protocol_configuration_reader: Some(ReaderConfiguration::from((
                    "addr_test_protocol_config",
                    "5b_protocol_config_vkey",
                ))),
            },
        )]);
        let mithril_networks =
            MithrilNetworks::parse(NETWORKS_JSON, &readers_configuration).unwrap();

        MithrilNetworksSignerGuesser::new(mithril_networks)
    }

    fn parse_json(value: Option<String>) -> Value {
        serde_json::from_str(&value.expect("Expected a JSON value, got None")).unwrap()
    }

    fn guesser_without_mithril_network() -> MithrilNetworksSignerGuesser {
        let mithril_networks = MithrilNetworks::parse("{}", &HashMap::new()).unwrap();

        MithrilNetworksSignerGuesser::new(mithril_networks)
    }

    #[test]
    fn guesser_is_usable_as_a_signer_guesser() {
        let guesser: Arc<dyn SignerGuesser> = Arc::new(guesser_without_mithril_network());

        let guess = guesser.guess(CardanoNetwork::Preview);

        let defaults = SignerRuntimeDefaults::from_cardano_network(CardanoNetwork::Preview);
        assert_eq!(defaults.run_interval, guess.run_interval);
    }

    #[test]
    fn guesses_the_runtime_defaults_of_the_cardano_network() {
        let guesser = guesser_without_mithril_network();

        for network in [
            CardanoNetwork::Mainnet,
            CardanoNetwork::Preprod,
            CardanoNetwork::Preview,
            CardanoNetwork::Devnet,
            CardanoNetwork::Private(4),
        ] {
            let defaults = SignerRuntimeDefaults::from_cardano_network(network);

            let guess = guesser.guess(network);

            assert_eq!(
                (
                    defaults.data_stores_directory,
                    defaults.store_retention_limit,
                    defaults.run_interval,
                    defaults.enable_metrics_server,
                    defaults.metrics_server_ip,
                ),
                (
                    guess.data_stores_directory.as_str(),
                    guess.store_retention_limit,
                    guess.run_interval,
                    guess.enable_metrics_server,
                    guess.metrics_server_ip.as_str(),
                ),
                "for {network:?}"
            );
        }
    }

    #[test]
    fn guesses_the_aggregator_endpoint_of_the_first_mithril_network() {
        let guess = guesser().guess(CardanoNetwork::Preview);

        assert_eq!(
            Some("https://aggregator.first-preview.example.com/aggregator".to_string()),
            guess.aggregator_endpoint
        );
    }

    #[test]
    fn guesses_the_era_reader_adapter_type_and_params_as_json() {
        let guess = guesser().guess(CardanoNetwork::Preview);

        assert_eq!(
            Some("cardano-chain".to_string()),
            guess.era_reader_adapter_type
        );
        assert_eq!(
            json!({ "address": "addr_test_era", "verification_key": "5b_era_vkey" }),
            parse_json(guess.era_reader_adapter_params)
        );
    }

    #[test]
    fn guesses_the_protocol_configuration_reader_config_as_json() {
        let guess = guesser().guess(CardanoNetwork::Preview);

        assert_eq!(
            json!({
                "type": "cardano-chain",
                "address": "addr_test_protocol_config",
                "verification_key": "5b_protocol_config_vkey"
            }),
            parse_json(guess.protocol_configuration_reader_adapter_config)
        );
    }

    #[test]
    fn leaves_the_readers_unset_when_the_mithril_network_declares_none() {
        let guess = guesser().guess(CardanoNetwork::Preprod);

        assert_eq!(
            Some("https://aggregator.first-preprod.example.com/aggregator".to_string()),
            guess.aggregator_endpoint
        );
        assert_eq!(None, guess.era_reader_adapter_type);
        assert_eq!(None, guess.era_reader_adapter_params);
        assert_eq!(None, guess.protocol_configuration_reader_adapter_config);
    }

    #[test]
    fn guesses_no_mithril_values_on_a_private_or_devnet_network() {
        for network in [CardanoNetwork::Devnet, CardanoNetwork::Private(4)] {
            let guess = guesser().guess(network);

            assert_eq!(
                (None, None, None, None),
                (
                    guess.aggregator_endpoint,
                    guess.era_reader_adapter_type,
                    guess.era_reader_adapter_params,
                    guess.protocol_configuration_reader_adapter_config,
                ),
                "for {network:?}"
            );
        }
    }

    #[test]
    fn embedded_guesser_guesses_an_aggregator_and_readers_for_each_public_network() {
        let guesser = MithrilNetworksSignerGuesser::embedded();

        for network in [
            CardanoNetwork::Mainnet,
            CardanoNetwork::Preprod,
            CardanoNetwork::Preview,
        ] {
            let guess = guesser.guess(network);

            assert!(guess.aggregator_endpoint.is_some(), "for {network:?}");
            assert!(guess.era_reader_adapter_type.is_some(), "for {network:?}");
            assert!(guess.era_reader_adapter_params.is_some(), "for {network:?}");
            assert!(
                guess.protocol_configuration_reader_adapter_config.is_some(),
                "for {network:?}"
            );
        }
    }
}
