//! Effect handler of the Mithril signer setup

use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::cardano::{CardanoDiscoverer, NodeDiscoverer};
use crate::runner::{EffectHandler, SetupResult};
use crate::schema::{FieldError, check_store};
use crate::setups::signer::{
    AGGREGATOR_ENDPOINT, DATA_STORES_DIRECTORY, ENABLE_METRICS_SERVER, ERA_READER_ADAPTER_PARAMS,
    ERA_READER_ADAPTER_TYPE, METRICS_SERVER_IP, PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
    RUN_INTERVAL, STORE_RETENTION_LIMIT, discovered_store, signer_schema,
};
use crate::store::{Origin, Store};

/// Era reader adapter parameters of the pre-release-preview network (`era.addr` and `era.vkey` in
/// `mithril-infra/configuration/pre-release-preview`), a long value
// Placeholder until the real guessing is implemented
const ERA_READER_ADAPTER_PARAMS_EXAMPLE: &str = r#"{"address": "addr_test1qrv5xfwh043mlc3vk5d97s4nmhxu7cmleyssvhx37gkfyejfe8d38v3vsfgetjafgrsdc49krug8wf04h5rmtengtejqlxrksk", "verification_key": "5b35352c3232382c3134342c38372c3133382c3133362c34382c382c31342c3138372c38352c3134382c39372c3233322c3235352c3232392c33382c3234342c3234372c3230342c3139382c31332c33312c3232322c32352c3136342c35322c3130322c39312c3132302c3230382c3134375d"}"#;

/// Protocol configuration reader adapter configuration of the pre-release-preview network
/// (`protocol-config.addr` and `protocol-config.vkey` in
/// `mithril-infra/configuration/pre-release-preview`)
// Placeholder until the real guessing is implemented
const PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG_EXAMPLE: &str = r#"{"type": "cardano-chain", "address": "addr_test1vzr8zwqdyj6egxe28gqvhrf760ulczljzkqyglltlpj7y2cuf2zka", "verification_key": "5b37372c3138332c3137312c3230312c31362c3231322c3234322c3131372c3232352c382c31322c3235332c36312c3233302c3133392c34372c3232332c3234362c3230322c38312c3139332c3230352c3235322c3134342c3234302c3131322c36302c3133392c3230372c32352c3131382c3232355d"}"#;

/// Result shown once the setup script is generated
pub const SIGNER_SETUP_RESULT: SetupResult = SetupResult {
    message: "The setup script of the Mithril signer is generated",
    // Placeholder of the command running the setup script, to update once the script exists
    command: "./mithril-signer-setup.sh --env-file ./mithril-signer.env",
};

/// Effect handler performing the I/O needed to setup a Mithril signer
pub struct SignerEffectHandler {
    discoverer: Arc<dyn NodeDiscoverer>,
}

impl SignerEffectHandler {
    /// Create an effect handler discovering the Cardano node with the given discoverer
    pub fn new(discoverer: Arc<dyn NodeDiscoverer>) -> Self {
        Self { discoverer }
    }

    /// Create an effect handler discovering the Cardano node running on the Linux host
    pub fn host() -> Self {
        Self::new(Arc::new(CardanoDiscoverer::host()))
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

    async fn guess(&self, mut store: Store) -> Result<Store, String> {
        // Hardcoded values until the real guessing is implemented
        for (key, value) in [
            (
                AGGREGATOR_ENDPOINT,
                "https://aggregator.pre-release-preview.api.mithril.network/aggregator",
            ),
            (ERA_READER_ADAPTER_TYPE, "cardano-chain"),
            (ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_PARAMS_EXAMPLE),
            (
                PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
                PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG_EXAMPLE,
            ),
            (DATA_STORES_DIRECTORY, "/opt/mithril/stores"),
            (STORE_RETENTION_LIMIT, "5"),
            (RUN_INTERVAL, "60000"),
            (ENABLE_METRICS_SERVER, "true"),
            (METRICS_SERVER_IP, "0.0.0.0"),
        ] {
            store.set(key, value, Origin::Guessed);
        }

        Ok(store)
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

    use anyhow::anyhow;

    use crate::discovery::cardano::{CardanoDiscovery, CardanoDiscoveryError};
    use crate::guessing::CardanoNetwork;
    use crate::setups::signer::{
        CARDANO_NODE_SOCKET_PATH, DB_DIRECTORY, NETWORK, OPERATIONAL_CERTIFICATE_PATH,
    };
    use crate::store::Entry;

    use super::*;

    /// Node discoverer returning the result built by the given function
    struct StubNodeDiscoverer(fn() -> Result<CardanoDiscovery, CardanoDiscoveryError>);

    #[async_trait]
    impl NodeDiscoverer for StubNodeDiscoverer {
        async fn discover(&self) -> Result<CardanoDiscovery, CardanoDiscoveryError> {
            (self.0)()
        }
    }

    fn handler_discovering(
        discover: fn() -> Result<CardanoDiscovery, CardanoDiscoveryError>,
    ) -> SignerEffectHandler {
        SignerEffectHandler::new(Arc::new(StubNodeDiscoverer(discover)))
    }

    /// Discovery of a preview block producer whose operational certificate was not found
    fn discovery_without_certificate() -> Result<CardanoDiscovery, CardanoDiscoveryError> {
        Ok(CardanoDiscovery {
            socket_path: Some(PathBuf::from("/ipc/node.socket")),
            database_dir: Some(PathBuf::from("/cardano/db")),
            network: Some(CardanoNetwork::Preview),
            kes_key_path: Some(PathBuf::from("/cardano/keys/kes.skey")),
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
