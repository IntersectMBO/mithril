//! Effect handler of the Mithril signer setup

use async_trait::async_trait;

use crate::runner::{EffectHandler, SetupResult};
use crate::schema::{FieldError, check_store};
use crate::setups::signer::{
    AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, DATA_STORES_DIRECTORY, DB_DIRECTORY,
    ENABLE_METRICS_SERVER, ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_TYPE, KES_SECRET_KEY_PATH,
    METRICS_SERVER_IP, NETWORK, NETWORK_MAGIC, PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
    RUN_INTERVAL, STORE_RETENTION_LIMIT, signer_schema,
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
pub struct SignerEffectHandler;

#[async_trait]
impl EffectHandler for SignerEffectHandler {
    async fn discover(&self) -> Result<Store, String> {
        // Hardcoded values until the real discovery is used, the operational certificate is left
        // unset to show a missing value
        let mut store = Store::default();
        for (key, value) in [
            (CARDANO_NODE_SOCKET_PATH, "/ipc/node.socket"),
            (DB_DIRECTORY, "/cardano/db"),
            (KES_SECRET_KEY_PATH, "/cardano/keys/kes.skey"),
        ] {
            store.set(key, value, Origin::Discovered);
        }

        Ok(store)
    }

    async fn guess(&self, mut store: Store) -> Result<Store, String> {
        // Hardcoded values until the real guessing is implemented, the network and its magic are
        // guessed from the network discovered from the node files
        for (key, value) in [
            (NETWORK, "preview"),
            (NETWORK_MAGIC, "2"),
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
    use crate::setups::signer::OPERATIONAL_CERTIFICATE_PATH;

    use super::*;

    async fn discovered_and_guessed_store() -> Store {
        let discovered = SignerEffectHandler.discover().await.unwrap();

        SignerEffectHandler.guess(discovered).await.unwrap()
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

        let result = SignerEffectHandler.validate(store).await;

        assert_eq!(Ok(()), result);
    }

    #[tokio::test]
    async fn validate_rejects_a_store_not_following_the_signer_schema() {
        let result = SignerEffectHandler.validate(Store::default()).await;

        assert!(result.is_err(), "Expected Err, got {result:?}");
    }

    #[tokio::test]
    async fn save_succeeds() {
        let result = SignerEffectHandler.export_to_artifact(Store::default()).await;

        assert_eq!(Ok(()), result);
    }
}
