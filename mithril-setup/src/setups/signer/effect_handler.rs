//! Effect handler of the Mithril signer setup

use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::cardano::{CardanoDiscoverer, NodeDiscoverer};
use crate::guessing::{MithrilNetworksSignerGuesser, SignerGuesser};
use crate::runner::{EffectHandler, SetupResult};
use crate::schema::{FieldError, apply_defaults, check_store};
use crate::setups::signer::{
    apply_guess, clear_guess, discovered_store, link_network, network_from_store, signer_schema,
};
use crate::store::Store;

/// Result shown once the setup script is generated
pub const SIGNER_SETUP_RESULT: SetupResult = SetupResult {
    message: "The setup script of the Mithril signer is generated",
    // Placeholder of the command running the setup script, to update once the script exists
    command: "./mithril-signer-setup.sh --env-file ./mithril-signer.env",
};

/// Effect handler performing the I/O needed to setup a Mithril signer
pub struct SignerEffectHandler {
    discoverer: Arc<dyn NodeDiscoverer>,
    guesser: Arc<dyn SignerGuesser>,
}

impl SignerEffectHandler {
    /// Create an effect handler discovering the Cardano node with the given discoverer, and
    /// guessing the signer values with the given guesser
    pub fn new(discoverer: Arc<dyn NodeDiscoverer>, guesser: Arc<dyn SignerGuesser>) -> Self {
        Self {
            discoverer,
            guesser,
        }
    }

    /// Create an effect handler discovering the Cardano node running on the Linux host, and
    /// guessing the signer values from the Mithril networks embedded at build time
    pub fn host() -> Self {
        Self::new(
            Arc::new(CardanoDiscoverer::host()),
            Arc::new(MithrilNetworksSignerGuesser::embedded()),
        )
    }
}

#[async_trait]
impl EffectHandler for SignerEffectHandler {
    async fn discover(&self) -> Result<Store, String> {
        self.discoverer
            .discover()
            .await
            .map(|discovery| discovered_store(&discovery))
            .map_err(|error| format!("{:#}", anyhow::Error::from(error)))
    }

    async fn guess(&self, store: Store) -> Result<Store, String> {
        let store = link_network(store);
        let store = match network_from_store(&store) {
            Some(network) => apply_guess(store, &self.guesser.guess(network)),
            // Without a Cardano network, nothing can be guessed: the review asks for the values,
            // without those guessed for a previous network
            None => clear_guess(store),
        };

        // Applied last so that the defaults only fill the values that no other source gives
        Ok(apply_defaults(&signer_schema(), store))
    }

    async fn validate(&self, store: Store) -> Result<(), Vec<FieldError>> {
        check_store(&signer_schema(), &store)
    }

    async fn export_to_artifact(&self, _store: Store) -> Result<(), String> {
        // The setup script is not generated yet
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use anyhow::anyhow;

    use crate::discovery::cardano::{CardanoDiscovery, CardanoDiscoveryError};
    use crate::guessing::{CardanoNetwork, SignerGuess};
    use crate::setups::signer::{
        AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, DATA_STORES_DIRECTORY, DB_DIRECTORY,
        ENABLE_METRICS_SERVER, METRICS_SERVER_IP, NETWORK, NETWORK_MAGIC,
        OPERATIONAL_CERTIFICATE_PATH, RUN_INTERVAL,
    };
    use crate::store::{Entry, Origin};

    use super::*;

    /// Node discoverer returning the result built by the given function
    struct StubNodeDiscoverer(fn() -> Result<CardanoDiscovery, CardanoDiscoveryError>);

    #[async_trait]
    impl NodeDiscoverer for StubNodeDiscoverer {
        async fn discover(&self) -> Result<CardanoDiscovery, CardanoDiscoveryError> {
            (self.0)()
        }
    }

    /// Signer guesser recording the Cardano networks it guesses for, and returning a guess
    /// following the signer schema, with an aggregator named after the network
    #[derive(Default)]
    struct SpySignerGuesser {
        guessed_networks: Mutex<Vec<CardanoNetwork>>,
    }

    impl SpySignerGuesser {
        fn guessed_networks(&self) -> Vec<CardanoNetwork> {
            self.guessed_networks.lock().unwrap().clone()
        }
    }

    impl SignerGuesser for SpySignerGuesser {
        fn guess(&self, network: CardanoNetwork) -> SignerGuess {
            self.guessed_networks.lock().unwrap().push(network);

            SignerGuess {
                aggregator_endpoint: Some(format!(
                    "https://aggregator.{}.example.com/aggregator",
                    network.name()
                )),
                era_reader_adapter_type: Some("cardano-chain".to_string()),
                era_reader_adapter_params: Some(
                    r#"{"address":"addr_era","verification_key":"5b_era"}"#.to_string(),
                ),
                protocol_configuration_reader_adapter_config: Some(
                    r#"{"type":"cardano-chain","address":"addr_pc","verification_key":"5b_pc"}"#
                        .to_string(),
                ),
                store_retention_limit: 5,
                run_interval: 60000,
            }
        }
    }

    fn handler_discovering(
        discover: fn() -> Result<CardanoDiscovery, CardanoDiscoveryError>,
    ) -> SignerEffectHandler {
        SignerEffectHandler::new(
            Arc::new(StubNodeDiscoverer(discover)),
            Arc::new(SpySignerGuesser::default()),
        )
    }

    fn handler_guessing_with(guesser: Arc<SpySignerGuesser>) -> SignerEffectHandler {
        SignerEffectHandler::new(
            Arc::new(StubNodeDiscoverer(discovery_without_certificate)),
            guesser,
        )
    }

    /// Discovery of a preview block producer whose operational certificate was not found
    fn discovery_without_certificate() -> Result<CardanoDiscovery, CardanoDiscoveryError> {
        Ok(CardanoDiscovery {
            socket_path: Some(PathBuf::from("/ipc/node.socket")),
            database_dir: Some(PathBuf::from("/cardano/db")),
            network: Some(CardanoNetwork::Preview),
            kes_key_path: Some(PathBuf::from("/cardano/keys/kes.skey")),
            service_user: Some("cardano".to_string()),
            ..CardanoDiscovery::dummy()
        })
    }

    fn handler() -> SignerEffectHandler {
        handler_discovering(discovery_without_certificate)
    }

    async fn discovered_and_guessed_store() -> Store {
        let handler = handler();
        let discovered = handler.discover().await.unwrap();

        handler.guess(discovered).await.unwrap()
    }

    #[test]
    fn host_handler_can_be_built() {
        // Building the handler only sets up the host probes, the machine is observed on discovery
        let _handler = SignerEffectHandler::host();
    }

    #[tokio::test]
    async fn discover_writes_the_discovered_facts_to_the_store() {
        let handler = handler_discovering(|| {
            Ok(CardanoDiscovery {
                socket_path: Some(PathBuf::from("/run/cardano/node.socket")),
                network: Some(CardanoNetwork::Preprod),
                operational_certificate_path: Some(PathBuf::from("/keys/opcert.cert")),
                ..CardanoDiscovery::dummy()
            })
        });

        let store = handler.discover().await.unwrap();

        let discovered = |value: &str| {
            Some(Entry {
                value: value.to_string(),
                origin: Origin::Discovered,
            })
        };
        assert_eq!(
            discovered("/run/cardano/node.socket"),
            store.get(CARDANO_NODE_SOCKET_PATH).cloned()
        );
        assert_eq!(discovered("preprod"), store.get(NETWORK).cloned());
        assert_eq!(
            discovered("/keys/opcert.cert"),
            store.get(OPERATIONAL_CERTIFICATE_PATH).cloned()
        );
        assert_eq!(None, store.get(DB_DIRECTORY));
    }

    #[tokio::test]
    async fn discover_fails_with_the_discovery_error_reason() {
        let handler = handler_discovering(|| Err(CardanoDiscoveryError::NoCardanoNode));

        let result = handler.discover().await;

        assert_eq!(Err("No running Cardano node found".to_string()), result);
    }

    #[tokio::test]
    async fn discover_fails_with_the_source_of_a_probe_error_in_its_reason() {
        let handler = handler_discovering(|| {
            Err(CardanoDiscoveryError::Probe(anyhow!(
                "process listing failed"
            )))
        });

        let result = handler.discover().await;

        assert_eq!(
            Err("Cardano node discovery failed: process listing failed".to_string()),
            result
        );
    }

    #[tokio::test]
    async fn discover_and_guess_set_all_the_required_values_but_the_certificate() {
        let store = discovered_and_guessed_store().await;

        assert_eq!(
            Err(vec![FieldError::new(
                OPERATIONAL_CERTIFICATE_PATH,
                "Operational certificate path is required"
            )]),
            check_store(&signer_schema(), &store)
        );
    }

    #[tokio::test]
    async fn guess_keeps_the_discovered_values_and_adds_guessed_ones() {
        let store = discovered_and_guessed_store().await;

        let origin = |key| store.get(key).map(|entry| entry.origin);
        assert_eq!(Some(Origin::Discovered), origin(CARDANO_NODE_SOCKET_PATH));
        assert_eq!(Some(Origin::Discovered), origin(NETWORK));
        assert_eq!(Some(Origin::Guessed), origin(AGGREGATOR_ENDPOINT));
    }

    #[tokio::test]
    async fn guess_passes_the_network_of_the_store_to_the_guesser() {
        let guesser = Arc::new(SpySignerGuesser::default());
        let mut store = Store::default();
        store.set(NETWORK_MAGIC, "1", Origin::Discovered);

        let store = handler_guessing_with(guesser.clone()).guess(store).await.unwrap();

        assert_eq!(vec![CardanoNetwork::Preprod], guesser.guessed_networks());
        assert_eq!(
            Some(Origin::Guessed),
            store.get(RUN_INTERVAL).map(|entry| entry.origin)
        );
    }

    #[tokio::test]
    async fn guess_only_sets_the_default_values_and_skips_the_guesser_without_network() {
        let guesser = Arc::new(SpySignerGuesser::default());
        let mut store = Store::default();
        store.set(NETWORK, "private", Origin::User);

        let guessed = handler_guessing_with(guesser.clone())
            .guess(store.clone())
            .await
            .unwrap();

        assert_eq!(apply_defaults(&signer_schema(), store), guessed);
        assert_eq!(Vec::<CardanoNetwork>::new(), guesser.guessed_networks());
    }

    #[tokio::test]
    async fn guess_sets_the_default_values_of_the_signer_schema() {
        let store = discovered_and_guessed_store().await;

        let default = |value: &str| {
            Some(Entry {
                value: value.to_string(),
                origin: Origin::Default,
            })
        };
        assert_eq!(
            (
                default("/opt/mithril/stores"),
                default("true"),
                default("0.0.0.0")
            ),
            (
                store.get(DATA_STORES_DIRECTORY).cloned(),
                store.get(ENABLE_METRICS_SERVER).cloned(),
                store.get(METRICS_SERVER_IP).cloned(),
            )
        );
    }

    #[tokio::test]
    async fn guess_keeps_the_user_values_over_the_default_ones() {
        let mut store = Store::default();
        store.set(ENABLE_METRICS_SERVER, "false", Origin::User);

        let store = handler().guess(store).await.unwrap();

        assert_eq!(
            Some(Entry {
                value: "false".to_string(),
                origin: Origin::User,
            }),
            store.get(ENABLE_METRICS_SERVER).cloned()
        );
    }

    #[tokio::test]
    async fn guess_keeps_the_user_values() {
        let mut store = Store::default();
        store.set(NETWORK, "preview", Origin::User);
        store.set(
            AGGREGATOR_ENDPOINT,
            "https://my-aggregator.example.com",
            Origin::User,
        );

        let store = handler().guess(store).await.unwrap();

        assert_eq!(
            Some(Entry {
                value: "https://my-aggregator.example.com".to_string(),
                origin: Origin::User,
            }),
            store.get(AGGREGATOR_ENDPOINT).cloned()
        );
    }

    #[tokio::test]
    async fn guess_replaces_the_values_guessed_for_the_previous_network() {
        let guesser = Arc::new(SpySignerGuesser::default());
        let handler = handler_guessing_with(guesser.clone());
        let discovered = handler.discover().await.unwrap();
        let mut store = handler.guess(discovered).await.unwrap();

        store.set(NETWORK, "preprod", Origin::User);
        let store = handler.guess(store).await.unwrap();

        assert_eq!(
            vec![CardanoNetwork::Preview, CardanoNetwork::Preprod],
            guesser.guessed_networks()
        );
        assert_eq!(
            Some(Entry {
                value: "https://aggregator.preprod.example.com/aggregator".to_string(),
                origin: Origin::Guessed,
            }),
            store.get(AGGREGATOR_ENDPOINT).cloned()
        );
    }

    #[tokio::test]
    async fn guess_unsets_the_values_guessed_for_the_previous_network_when_no_network_is_known() {
        let guesser = Arc::new(SpySignerGuesser::default());
        let handler = handler_guessing_with(guesser.clone());
        let discovered = handler.discover().await.unwrap();
        let mut store = handler.guess(discovered).await.unwrap();

        store.unset(NETWORK_MAGIC);
        store.set(NETWORK, "private", Origin::User);
        let store = handler.guess(store).await.unwrap();

        assert_eq!(vec![CardanoNetwork::Preview], guesser.guessed_networks());
        assert_eq!(
            (None, None),
            (store.get(AGGREGATOR_ENDPOINT), store.get(RUN_INTERVAL))
        );
    }

    #[tokio::test]
    async fn guess_links_the_network_name_to_the_magic_changed_by_the_user() {
        let guesser = Arc::new(SpySignerGuesser::default());
        let handler = handler_guessing_with(guesser.clone());
        let mut store = handler.discover().await.unwrap();

        store.set(NETWORK_MAGIC, "1", Origin::User);
        let store = handler.guess(store).await.unwrap();

        assert_eq!(vec![CardanoNetwork::Preprod], guesser.guessed_networks());
        assert_eq!(
            Some(Entry {
                value: "preprod".to_string(),
                origin: Origin::Guessed,
            }),
            store.get(NETWORK).cloned()
        );
    }

    #[tokio::test]
    async fn validate_accepts_the_discovered_and_guessed_store_once_completed() {
        let mut store = discovered_and_guessed_store().await;
        store.set(
            OPERATIONAL_CERTIFICATE_PATH,
            "/cardano/keys/node.cert",
            Origin::User,
        );

        let result = handler().validate(store).await;

        assert_eq!(Ok(()), result);
    }

    #[tokio::test]
    async fn validate_rejects_a_store_not_following_the_signer_schema() {
        let result = handler().validate(Store::default()).await;

        assert!(result.is_err(), "Expected Err, got {result:?}");
    }

    #[tokio::test]
    async fn save_succeeds() {
        let result = handler().export_to_artifact(Store::default()).await;

        assert_eq!(Ok(()), result);
    }
}
