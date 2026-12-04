//! Guessing of the configuration values of a Mithril signer

use crate::guessing::{CardanoNetwork, MithrilNetworks, SignerRuntimeDefaults};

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
    #[expect(dead_code, reason = "read once the Mithril network values are guessed")]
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

        SignerGuess {
            aggregator_endpoint: None,
            era_reader_adapter_type: None,
            era_reader_adapter_params: None,
            protocol_configuration_reader_adapter_config: None,
            data_stores_directory: defaults.data_stores_directory.to_string(),
            store_retention_limit: defaults.store_retention_limit,
            run_interval: defaults.run_interval,
            enable_metrics_server: defaults.enable_metrics_server,
            metrics_server_ip: defaults.metrics_server_ip.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;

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
}
