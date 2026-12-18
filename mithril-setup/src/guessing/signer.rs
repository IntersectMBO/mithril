//! Guessing of the configuration values of a Mithril signer

use serde_json::json;

use crate::guessing::{
    CardanoNetwork, DmqNetwork, MithrilNetworks, ReaderAdapter, SignerRuntimeDefaults,
};

/// Configuration values of a Mithril signer guessed for a Cardano network
///
/// A value that can't be guessed is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerGuessedConfig {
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

    /// Maximum number of epochs to keep in internal stores
    pub store_retention_limit: u64,

    /// Interval in milliseconds between two runtime cycles of the signer
    pub run_interval: u64,

    /// Version of the DMQ node to install, the minimum one supported on the Cardano network
    pub dmq_version: Option<String>,

    /// Magic number of the DMQ network paired with the Cardano network
    pub dmq_network_magic: Option<u64>,
}

/// Guesses the configuration values of a Mithril signer
pub trait SignerGuesserConfig: Send + Sync {
    /// Guess the configuration values of a signer running on the given Cardano network
    fn guess(&self, network: CardanoNetwork) -> SignerGuessedConfig;
}

/// Guesses the configuration values of a Mithril signer from the known Mithril networks
///
/// The signer joins the first Mithril network running on its Cardano network.
pub struct MithrilNetworksSignerGuesserConfig {
    mithril_networks: MithrilNetworks,
}

impl MithrilNetworksSignerGuesserConfig {
    /// Create a guesser picking the Mithril network among the given ones
    pub fn new(mithril_networks: MithrilNetworks) -> Self {
        Self { mithril_networks }
    }

    /// Create a guesser picking the Mithril network among the ones embedded at build time
    pub fn embedded() -> Self {
        Self::new(MithrilNetworks::embedded())
    }
}

impl SignerGuesserConfig for MithrilNetworksSignerGuesserConfig {
    fn guess(&self, network: CardanoNetwork) -> SignerGuessedConfig {
        let defaults = SignerRuntimeDefaults::from_cardano_network(network);
        let mithril_network = self.mithril_networks.select(network, None);
        let era_reader = mithril_network.and_then(|network| network.era_reader.as_ref());
        let protocol_configuration_reader =
            mithril_network.and_then(|network| network.protocol_configuration_reader.as_ref());

        SignerGuessedConfig {
            aggregator_endpoint: mithril_network
                .and_then(|network| network.aggregator_endpoint.clone()),
            era_reader_adapter_type: era_reader.map(|reader| reader.adapter_type.clone()),
            era_reader_adapter_params: era_reader.map(era_reader_adapter_params),
            protocol_configuration_reader_adapter_config: protocol_configuration_reader
                .map(protocol_configuration_reader_adapter_config),
            store_retention_limit: defaults.store_retention_limit,
            run_interval: defaults.run_interval,
            dmq_version: self.mithril_networks.dmq_minimum_version(network).map(str::to_string),
            dmq_network_magic: DmqNetwork::from_cardano_network(network)
                .map(|dmq_network| dmq_network.magic()),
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
            "dmq-minimum-version": "0.8.0.0",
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

    fn guesser() -> MithrilNetworksSignerGuesserConfig {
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

        MithrilNetworksSignerGuesserConfig::new(mithril_networks)
    }

    fn parse_json(value: Option<String>) -> Value {
        serde_json::from_str(&value.expect("Expected a JSON value, got None")).unwrap()
    }

    fn guesser_without_mithril_network() -> MithrilNetworksSignerGuesserConfig {
        let mithril_networks = MithrilNetworks::parse("{}", &HashMap::new()).unwrap();

        MithrilNetworksSignerGuesserConfig::new(mithril_networks)
    }

    #[test]
    fn guesser_is_usable_as_a_signer_guesser() {
        let guesser: Arc<dyn SignerGuesserConfig> = Arc::new(guesser_without_mithril_network());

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
                (defaults.store_retention_limit, defaults.run_interval),
                (guess.store_retention_limit, guess.run_interval),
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
    fn guesses_the_dmq_version_of_the_cardano_network() {
        let guess = guesser().guess(CardanoNetwork::Preview);

        assert_eq!(Some("0.8.0.0".to_string()), guess.dmq_version);
    }

    #[test]
    fn guesses_no_dmq_version_when_networks_json_does_not_declare_it() {
        for network in [
            CardanoNetwork::Preprod,
            CardanoNetwork::Devnet,
            CardanoNetwork::Private(4),
        ] {
            let guess = guesser().guess(network);

            assert_eq!(None, guess.dmq_version, "for {network:?}");
        }
    }

    #[test]
    fn guesses_the_magic_of_the_dmq_network_paired_with_the_cardano_network() {
        let guesser = guesser_without_mithril_network();

        for network in [
            CardanoNetwork::Mainnet,
            CardanoNetwork::Preprod,
            CardanoNetwork::Preview,
            CardanoNetwork::Devnet,
        ] {
            let expected = DmqNetwork::from_cardano_network(network).map(|dmq| dmq.magic());

            let guess = guesser.guess(network);

            assert!(expected.is_some(), "for {network:?}");
            assert_eq!(expected, guess.dmq_network_magic, "for {network:?}");
        }
    }

    #[test]
    fn guesses_no_dmq_magic_on_a_private_network() {
        let guess = guesser().guess(CardanoNetwork::Private(4));

        assert_eq!(None, guess.dmq_network_magic);
    }

    #[test]
    fn embedded_guesser_guesses_the_local_aggregator_on_the_devnet() {
        let guess = MithrilNetworksSignerGuesserConfig::embedded().guess(CardanoNetwork::Devnet);

        assert_eq!(
            Some("http://localhost:8080/aggregator".to_string()),
            guess.aggregator_endpoint
        );
    }

    #[test]
    fn embedded_guesser_guesses_an_aggregator_and_readers_for_each_public_network() {
        let guesser = MithrilNetworksSignerGuesserConfig::embedded();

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
            assert!(guess.dmq_version.is_some(), "for {network:?}");
            assert!(guess.dmq_network_magic.is_some(), "for {network:?}");
        }
    }
}
