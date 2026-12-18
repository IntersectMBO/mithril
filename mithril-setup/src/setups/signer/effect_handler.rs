//! Effect handler of the Mithril signer setup

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use async_trait::async_trait;

use crate::StdResult;
use crate::discovery::cardano::{CardanoDiscoverer, NodeDiscoverer};
use crate::guessing::{MithrilNetworksSignerGuesserConfig, SignerGuesserConfig};
use crate::runner::{EffectHandler, SetupResult};
use crate::schema::{FieldError, apply_defaults, check_store};
use crate::setups::signer::{
    SIGNER_SETUP_SCRIPT_NAME, SignerStore, signer_schema, signer_setup_script,
};
use crate::store::Store;

/// Result shown once the setup script is generated
pub const SIGNER_SETUP_RESULT: SetupResult = SetupResult {
    message: "The setup script of the Mithril signer is generated",
    command: "./mithril-signer-setup.sh install",
    additional_info: Some(
        "See more about the DMQ node and its firewall configuration in the output generated setup script",
    ),
};

/// Permissions of the generated setup script: executable by everyone, writable by its owner
#[cfg(unix)]
const SIGNER_SETUP_SCRIPT_MODE: u32 = 0o755;

/// Effect handler performing the I/O needed to setup a Mithril signer
pub struct SignerEffectHandler {
    discoverer: Arc<dyn NodeDiscoverer>,
    guesser: Arc<dyn SignerGuesserConfig>,
    output_dir: PathBuf,
}

impl SignerEffectHandler {
    /// Create an effect handler discovering the Cardano node with the given discoverer, and
    /// guessing the signer values with the given guesser
    ///
    /// The setup script is written in the current directory, see [Self::with_output_dir].
    pub fn new(discoverer: Arc<dyn NodeDiscoverer>, guesser: Arc<dyn SignerGuesserConfig>) -> Self {
        Self {
            discoverer,
            guesser,
            output_dir: PathBuf::from("."),
        }
    }

    /// Write the setup script in the given directory
    pub fn with_output_dir(mut self, output_dir: &Path) -> Self {
        self.output_dir = output_dir.to_path_buf();
        self
    }

    /// Path of the generated setup script
    pub fn setup_script_path(&self) -> PathBuf {
        self.output_dir.join(SIGNER_SETUP_SCRIPT_NAME)
    }

    /// Create an effect handler discovering the Cardano node running on the Linux host, and
    /// guessing the signer values from the Mithril networks embedded at build time
    pub fn host() -> Self {
        Self::new(
            Arc::new(CardanoDiscoverer::host()),
            Arc::new(MithrilNetworksSignerGuesserConfig::embedded()),
        )
    }
}

#[async_trait]
impl EffectHandler for SignerEffectHandler {
    async fn discover(&self) -> StdResult<Store> {
        let discovery = self.discoverer.discover().await?;

        Ok(Store::from_discovery(&discovery))
    }

    async fn guess(&self, store: Store) -> StdResult<Store> {
        let store = store.link_network();
        let store = match store.network_from_store() {
            Some(network) => store.apply_guess(&self.guesser.guess(network)),
            // Without a Cardano network, nothing can be guessed: the review asks for the values,
            // without those guessed for a previous network
            None => store.clear_guess(),
        };

        // Applied last so that the defaults only fill the values that no other source gives
        Ok(apply_defaults(&signer_schema(), store))
    }

    async fn validate(&self, store: Store) -> Result<(), Vec<FieldError>> {
        check_store(&signer_schema(), &store)
    }

    async fn export_to_artifact(&self, store: Store) -> StdResult<()> {
        let script = signer_setup_script(&store)
            .with_context(|| "Could not generate the setup script of the Mithril signer")?;
        let path = self.setup_script_path();

        tokio::fs::write(&path, script)
            .await
            .with_context(|| format!("Could not write the setup script '{}'", path.display()))?;
        // Set after the write: the mode given on creation is reduced by the umask, and the
        // mode of an existing file is kept
        #[cfg(unix)]
        tokio::fs::set_permissions(
            &path,
            std::fs::Permissions::from_mode(SIGNER_SETUP_SCRIPT_MODE),
        )
        .await
        .with_context(|| {
            format!(
                "Could not make the setup script '{}' executable",
                path.display()
            )
        })?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use anyhow::anyhow;

    use crate::discovery::cardano::{CardanoDiscovery, CardanoDiscoveryError, NodeRole};
    use crate::guessing::{CardanoNetwork, SignerGuessedConfig};
    use crate::setups::signer::{
        AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, DATA_STORES_DIRECTORY, DB_DIRECTORY,
        DMQ_INSTALL_DIR, DMQ_NETWORK_MAGIC, DMQ_VERSION, ENABLE_METRICS_SERVER, INSTALL_DMQ,
        METRICS_SERVER_IP, MITHRIL_INSTALL_DIR, NETWORK, NETWORK_MAGIC,
        OPERATIONAL_CERTIFICATE_PATH, RUN_INTERVAL,
    };
    use crate::store::{Entry, Origin};
    use crate::test_dir;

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

    impl SignerGuesserConfig for SpySignerGuesser {
        fn guess(&self, network: CardanoNetwork) -> SignerGuessedConfig {
            self.guessed_networks.lock().unwrap().push(network);

            SignerGuessedConfig {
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
                // Like the embedded guesser: a DMQ version for the public networks only, and no
                // DMQ network for a private network
                dmq_version: match network {
                    CardanoNetwork::Mainnet | CardanoNetwork::Preprod | CardanoNetwork::Preview => {
                        Some("0.9.1.0".to_string())
                    }
                    _ => None,
                },
                dmq_network_magic: match network {
                    CardanoNetwork::Private(_) => None,
                    _ => Some(2147483650),
                },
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

        let error = handler.discover().await.unwrap_err();

        assert_eq!("No running Cardano node found", format!("{error:#}"));
    }

    #[tokio::test]
    async fn discover_fails_with_the_source_of_a_probe_error_in_its_reason() {
        let handler = handler_discovering(|| {
            Err(CardanoDiscoveryError::Probe(anyhow!(
                "process listing failed"
            )))
        });

        let error = handler.discover().await.unwrap_err();

        assert_eq!(
            "Cardano node discovery failed: process listing failed",
            format!("{error:#}")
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

        // Without a network, there is no DMQ network to install a DMQ node on
        store.set(INSTALL_DMQ, "false", Origin::Guessed);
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
                default("/opt/mithril"),
                default("/opt/mithril/stores"),
                default("true"),
                default("0.0.0.0"),
                default("/opt/dmq"),
            ),
            (
                store.get(MITHRIL_INSTALL_DIR).cloned(),
                store.get(DATA_STORES_DIRECTORY).cloned(),
                store.get(ENABLE_METRICS_SERVER).cloned(),
                store.get(METRICS_SERVER_IP).cloned(),
                store.get(DMQ_INSTALL_DIR).cloned(),
            )
        );
    }

    mod dmq_values {
        use super::*;

        async fn guess_for(values: &[(&str, &str)]) -> Store {
            let mut store = Store::default();
            for (key, value) in values {
                store.set(key, value, Origin::User);
            }

            handler().guess(store).await.unwrap()
        }

        fn entry(store: &Store, key: &str) -> Option<(String, Origin)> {
            store.get(key).map(|entry| (entry.value.clone(), entry.origin))
        }

        #[tokio::test]
        async fn guess_sets_the_dmq_version_and_magic_of_a_public_network() {
            let store = guess_for(&[(NETWORK, "preview")]).await;

            assert_eq!(
                Some(("true".to_string(), Origin::Default)),
                entry(&store, INSTALL_DMQ)
            );
            assert_eq!(
                Some(("0.9.1.0".to_string(), Origin::Guessed)),
                entry(&store, DMQ_VERSION)
            );
            assert_eq!(
                Some(("2147483650".to_string(), Origin::Guessed)),
                entry(&store, DMQ_NETWORK_MAGIC)
            );
        }

        #[tokio::test]
        async fn guess_falls_back_on_the_default_dmq_version_when_none_is_guessed() {
            let store = guess_for(&[(NETWORK, "devnet")]).await;

            assert_eq!(
                Some(("0.8.0.0".to_string(), Origin::Default)),
                entry(&store, DMQ_VERSION)
            );
            assert_eq!(
                Some(("2147483650".to_string(), Origin::Guessed)),
                entry(&store, DMQ_NETWORK_MAGIC)
            );
        }

        #[tokio::test]
        async fn guess_does_not_install_dmq_without_network() {
            let store = guess_for(&[(NETWORK, "private")]).await;

            assert_eq!(
                Some(("0.8.0.0".to_string(), Origin::Default)),
                entry(&store, DMQ_VERSION)
            );
            assert_eq!(None, entry(&store, DMQ_NETWORK_MAGIC));
            assert_eq!(
                Some(("false".to_string(), Origin::Guessed)),
                entry(&store, INSTALL_DMQ)
            );
        }

        #[tokio::test]
        async fn guess_keeps_install_dmq_set_by_the_user_on_a_private_network() {
            let store = guess_for(&[(NETWORK_MAGIC, "4"), (INSTALL_DMQ, "true")]).await;

            assert_eq!(
                Some(("true".to_string(), Origin::User)),
                entry(&store, INSTALL_DMQ)
            );
        }

        #[tokio::test]
        async fn guess_keeps_install_dmq_off_for_a_discovered_relay() {
            let handler = handler_discovering(|| {
                Ok(CardanoDiscovery {
                    role: NodeRole::Relay,
                    network: Some(CardanoNetwork::Preview),
                    ..CardanoDiscovery::dummy()
                })
            });
            let discovered = handler.discover().await.unwrap();

            let store = handler.guess(discovered).await.unwrap();

            assert_eq!(
                Some(("false".to_string(), Origin::Discovered)),
                entry(&store, INSTALL_DMQ)
            );
        }

        #[tokio::test]
        async fn guess_replaces_the_dmq_values_guessed_for_a_public_network_by_a_private_one() {
            let handler = handler();
            let discovered = handler.discover().await.unwrap();
            let mut store = handler.guess(discovered).await.unwrap();
            assert_eq!(
                Some(("0.9.1.0".to_string(), Origin::Guessed)),
                entry(&store, DMQ_VERSION)
            );

            store.set(NETWORK_MAGIC, "4", Origin::User);
            let store = handler.guess(store).await.unwrap();

            assert_eq!(
                Some(("0.8.0.0".to_string(), Origin::Default)),
                entry(&store, DMQ_VERSION)
            );
            assert_eq!(None, entry(&store, DMQ_NETWORK_MAGIC));
            assert_eq!(
                Some(("false".to_string(), Origin::Guessed)),
                entry(&store, INSTALL_DMQ)
            );

            // And back to a public network
            let mut store = store;
            store.set(NETWORK_MAGIC, "2", Origin::User);
            let store = handler.guess(store).await.unwrap();

            assert_eq!(
                Some(("true".to_string(), Origin::Default)),
                entry(&store, INSTALL_DMQ)
            );
        }
    }

    #[tokio::test]
    async fn guess_keeps_the_user_values_over_the_default_ones() {
        let mut store = Store::default();
        store.set(ENABLE_METRICS_SERVER, "false", Origin::User);
        store.set(MITHRIL_INSTALL_DIR, "/srv/mithril", Origin::User);
        store.set(DMQ_INSTALL_DIR, "/srv/dmq", Origin::User);

        let store = handler().guess(store).await.unwrap();

        let user = |value: &str| {
            Some(Entry {
                value: value.to_string(),
                origin: Origin::User,
            })
        };
        assert_eq!(
            (user("false"), user("/srv/mithril"), user("/srv/dmq")),
            (
                store.get(ENABLE_METRICS_SERVER).cloned(),
                store.get(MITHRIL_INSTALL_DIR).cloned(),
                store.get(DMQ_INSTALL_DIR).cloned(),
            )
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

    /// Store discovered and guessed, completed by the user with the missing certificate
    async fn complete_store() -> Store {
        let mut store = discovered_and_guessed_store().await;
        store.set(
            OPERATIONAL_CERTIFICATE_PATH,
            "/cardano/keys/node.cert",
            Origin::User,
        );
        store
    }

    /// The given script without its line holding the generation date, that changes every second
    #[cfg(unix)]
    fn without_generation_line(script: &str) -> String {
        script
            .lines()
            .filter(|line| !line.starts_with("# Generated by "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[cfg(unix)]
    fn file_mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn setup_script_is_written_in_the_current_directory_by_default() {
        assert_eq!(
            PathBuf::from("./mithril-signer-setup.sh"),
            SignerEffectHandler::host().setup_script_path()
        );
    }

    #[test]
    fn setup_result_runs_the_generated_script_without_sudo() {
        assert_eq!(
            format!("./{SIGNER_SETUP_SCRIPT_NAME} install"),
            SIGNER_SETUP_RESULT.command
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn export_writes_the_executable_setup_script_in_the_output_dir() {
        let dir = test_dir!();
        let store = complete_store().await;
        let handler = handler().with_output_dir(&dir);

        handler.export_to_artifact(store.clone()).await.unwrap();

        let path = dir.join(SIGNER_SETUP_SCRIPT_NAME);
        assert_eq!(
            without_generation_line(&signer_setup_script(&store).unwrap()),
            without_generation_line(&std::fs::read_to_string(&path).unwrap())
        );
        assert_eq!(0o755, file_mode(&path));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn export_replaces_an_existing_setup_script_and_makes_it_executable() {
        let dir = test_dir!();
        let path = dir.join(SIGNER_SETUP_SCRIPT_NAME);
        std::fs::write(&path, "previous script").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let store = complete_store().await;

        handler()
            .with_output_dir(&dir)
            .export_to_artifact(store.clone())
            .await
            .unwrap();

        assert_eq!(
            without_generation_line(&signer_setup_script(&store).unwrap()),
            without_generation_line(&std::fs::read_to_string(&path).unwrap())
        );
        assert_eq!(0o755, file_mode(&path));
    }

    #[tokio::test]
    async fn export_fails_without_writing_when_a_required_value_is_missing() {
        let dir = test_dir!();

        let error = handler()
            .with_output_dir(&dir)
            .export_to_artifact(discovered_and_guessed_store().await)
            .await
            .unwrap_err();

        assert_eq!(
            "Could not generate the setup script of the Mithril signer: \
             The value of 'operational_certificate_path' is required, but it is not set",
            format!("{error:#}")
        );
        assert!(!dir.join(SIGNER_SETUP_SCRIPT_NAME).exists());
    }

    #[tokio::test]
    async fn export_fails_when_the_output_dir_does_not_exist() {
        let dir = test_dir!().join("missing");

        let error = handler()
            .with_output_dir(&dir)
            .export_to_artifact(complete_store().await)
            .await
            .unwrap_err();

        assert!(
            format!("{error:#}").starts_with(&format!(
                "Could not write the setup script '{}'",
                dir.join(SIGNER_SETUP_SCRIPT_NAME).display()
            )),
            "{error:#}"
        );
    }
}
