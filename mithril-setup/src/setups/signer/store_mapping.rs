//! Mapping between the discovered and guessed facts and the store of the signer setup

use std::path::Path;

use crate::discovery::cardano::CardanoDiscovery;
use crate::guessing::{CardanoNetwork, SignerGuess};
use crate::setups::signer::{
    AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, DATA_STORES_DIRECTORY, DB_DIRECTORY,
    ENABLE_METRICS_SERVER, ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_TYPE, KES_SECRET_KEY_PATH,
    METRICS_SERVER_IP, NETWORK, NETWORK_MAGIC, OPERATIONAL_CERTIFICATE_PATH,
    PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG, RUN_INTERVAL, STORE_RETENTION_LIMIT,
};
use crate::store::{Origin, Store};

/// Store holding the facts discovered about the Cardano node, as [Origin::Discovered] values
///
/// A fact that was not discovered leaves its key unset.
pub fn discovered_store(discovery: &CardanoDiscovery) -> Store {
    let path_value = |path: &Option<_>| path.as_deref().map(|p: &Path| p.display().to_string());
    let facts = [
        (CARDANO_NODE_SOCKET_PATH, path_value(&discovery.socket_path)),
        (DB_DIRECTORY, path_value(&discovery.database_dir)),
        (NETWORK, discovery.network.map(|n| n.name().to_string())),
        (
            NETWORK_MAGIC,
            discovery.network.map(|n| n.magic().to_string()),
        ),
        (KES_SECRET_KEY_PATH, path_value(&discovery.kes_key_path)),
        (
            OPERATIONAL_CERTIFICATE_PATH,
            path_value(&discovery.operational_certificate_path),
        ),
    ];

    let mut store = Store::default();
    for (key, value) in facts {
        if let Some(value) = value {
            store.set(key, &value, Origin::Discovered);
        }
    }

    store
}

/// Cardano network of the store, read from its network magic, or from its network name when the
/// magic is not set or is not a number
///
/// `None` when neither gives a network, ie: a `private` network without its magic.
pub fn network_from_store(store: &Store) -> Option<CardanoNetwork> {
    let value = |key| store.get(key).map(|entry| entry.value.trim());

    value(NETWORK_MAGIC)
        .and_then(|magic| magic.parse().ok())
        .map(CardanoNetwork::from_magic)
        .or_else(|| value(NETWORK).and_then(CardanoNetwork::from_name))
}

/// Store with the guessed values written as [Origin::Guessed] values
///
/// A guessed value is written only on a key that is unset or already guessed, so that the
/// discovered and user values are kept. A value that can't be guessed leaves its key as is.
pub fn apply_guess(mut store: Store, guess: &SignerGuess) -> Store {
    let values = [
        (AGGREGATOR_ENDPOINT, guess.aggregator_endpoint.clone()),
        (
            ERA_READER_ADAPTER_TYPE,
            guess.era_reader_adapter_type.clone(),
        ),
        (
            ERA_READER_ADAPTER_PARAMS,
            guess.era_reader_adapter_params.clone(),
        ),
        (
            PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
            guess.protocol_configuration_reader_adapter_config.clone(),
        ),
        (
            DATA_STORES_DIRECTORY,
            Some(guess.data_stores_directory.clone()),
        ),
        (
            STORE_RETENTION_LIMIT,
            Some(guess.store_retention_limit.to_string()),
        ),
        (RUN_INTERVAL, Some(guess.run_interval.to_string())),
        (
            ENABLE_METRICS_SERVER,
            Some(guess.enable_metrics_server.to_string()),
        ),
        (METRICS_SERVER_IP, Some(guess.metrics_server_ip.clone())),
    ];

    for (key, value) in values {
        let replaceable = store.get(key).is_none_or(|entry| entry.origin == Origin::Guessed);
        if let Some(value) = value
            && replaceable
        {
            store.set(key, &value, Origin::Guessed);
        }
    }

    store
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::setups::signer::signer_schema;
    use crate::store::Entry;

    use super::*;

    fn discovered(value: &str) -> Option<Entry> {
        Some(Entry {
            value: value.to_string(),
            origin: Origin::Discovered,
        })
    }

    #[test]
    fn maps_the_socket_path_and_database_dir() {
        let store = discovered_store(&CardanoDiscovery {
            socket_path: Some(PathBuf::from("/ipc/node.socket")),
            database_dir: Some(PathBuf::from("/cardano/db")),
            ..CardanoDiscovery::dummy()
        });

        assert_eq!(
            discovered("/ipc/node.socket"),
            store.get(CARDANO_NODE_SOCKET_PATH).cloned()
        );
        assert_eq!(discovered("/cardano/db"), store.get(DB_DIRECTORY).cloned());
    }

    #[test]
    fn maps_the_network_name_and_magic() {
        let store = discovered_store(&CardanoDiscovery {
            network: Some(CardanoNetwork::Preview),
            ..CardanoDiscovery::dummy()
        });

        assert_eq!(discovered("preview"), store.get(NETWORK).cloned());
        assert_eq!(discovered("2"), store.get(NETWORK_MAGIC).cloned());
    }

    #[test]
    fn maps_the_kes_key_and_operational_certificate_paths() {
        let store = discovered_store(&CardanoDiscovery {
            kes_key_path: Some(PathBuf::from("/cardano/keys/kes.skey")),
            operational_certificate_path: Some(PathBuf::from("/cardano/keys/node.cert")),
            ..CardanoDiscovery::dummy()
        });

        assert_eq!(
            discovered("/cardano/keys/kes.skey"),
            store.get(KES_SECRET_KEY_PATH).cloned()
        );
        assert_eq!(
            discovered("/cardano/keys/node.cert"),
            store.get(OPERATIONAL_CERTIFICATE_PATH).cloned()
        );
    }

    #[test]
    fn discovered_keys_all_belong_to_the_signer_schema() {
        let store = discovered_store(&CardanoDiscovery {
            socket_path: Some(PathBuf::from("/ipc/node.socket")),
            database_dir: Some(PathBuf::from("/cardano/db")),
            network: Some(CardanoNetwork::Preview),
            kes_key_path: Some(PathBuf::from("/cardano/keys/kes.skey")),
            operational_certificate_path: Some(PathBuf::from("/cardano/keys/node.cert")),
            ..CardanoDiscovery::dummy()
        });

        let mut schema_only = Store::default();
        for spec in signer_schema() {
            if let Some(entry) = store.get(spec.key) {
                schema_only.set(spec.key, &entry.value, entry.origin);
            }
        }

        assert_eq!(schema_only, store);
    }

    #[test]
    fn leaves_undiscovered_facts_unset() {
        let store = discovered_store(&CardanoDiscovery::dummy());

        assert_eq!(Store::default(), store);
    }

    fn store_with(values: &[(&str, &str)]) -> Store {
        let mut store = Store::default();
        for (key, value) in values {
            store.set(key, value, Origin::User);
        }
        store
    }

    #[test]
    fn network_from_store_prefers_the_magic() {
        assert_eq!(
            Some(CardanoNetwork::Preview),
            network_from_store(&store_with(&[(NETWORK, "preprod"), (NETWORK_MAGIC, "2")]))
        );
        assert_eq!(
            Some(CardanoNetwork::Private(4)),
            network_from_store(&store_with(&[(NETWORK, "private"), (NETWORK_MAGIC, "4")]))
        );
    }

    #[test]
    fn network_from_store_falls_back_on_the_name() {
        assert_eq!(
            Some(CardanoNetwork::Preprod),
            network_from_store(&store_with(&[(NETWORK, "preprod")]))
        );
        assert_eq!(
            Some(CardanoNetwork::Mainnet),
            network_from_store(&store_with(&[
                (NETWORK, "mainnet"),
                (NETWORK_MAGIC, "not a number")
            ]))
        );
    }

    #[test]
    fn network_from_store_is_none_without_usable_value() {
        for values in [
            &[][..],
            &[(NETWORK, "private")][..],
            &[(NETWORK, "unknown"), (NETWORK_MAGIC, "-1")][..],
        ] {
            assert_eq!(
                None,
                network_from_store(&store_with(values)),
                "for {values:?}"
            );
        }
    }

    fn full_guess() -> SignerGuess {
        SignerGuess {
            aggregator_endpoint: Some("https://aggregator.example.com/aggregator".to_string()),
            era_reader_adapter_type: Some("cardano-chain".to_string()),
            era_reader_adapter_params: Some(r#"{"address":"addr_era"}"#.to_string()),
            protocol_configuration_reader_adapter_config: Some(
                r#"{"type":"cardano-chain"}"#.to_string(),
            ),
            data_stores_directory: "/opt/mithril/stores".to_string(),
            store_retention_limit: 5,
            run_interval: 60000,
            enable_metrics_server: true,
            metrics_server_ip: "0.0.0.0".to_string(),
        }
    }

    fn guessed(value: &str) -> Option<Entry> {
        Some(Entry {
            value: value.to_string(),
            origin: Origin::Guessed,
        })
    }

    #[test]
    fn sets_guessed_values_on_unset_keys() {
        let store = apply_guess(Store::default(), &full_guess());

        for (key, value) in [
            (
                AGGREGATOR_ENDPOINT,
                "https://aggregator.example.com/aggregator",
            ),
            (ERA_READER_ADAPTER_TYPE, "cardano-chain"),
            (ERA_READER_ADAPTER_PARAMS, r#"{"address":"addr_era"}"#),
            (
                PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
                r#"{"type":"cardano-chain"}"#,
            ),
            (DATA_STORES_DIRECTORY, "/opt/mithril/stores"),
            (STORE_RETENTION_LIMIT, "5"),
            (RUN_INTERVAL, "60000"),
            (ENABLE_METRICS_SERVER, "true"),
            (METRICS_SERVER_IP, "0.0.0.0"),
        ] {
            assert_eq!(guessed(value), store.get(key).cloned(), "for {key}");
        }
    }

    #[test]
    fn leaves_none_values_unset() {
        let store = apply_guess(
            Store::default(),
            &SignerGuess {
                aggregator_endpoint: None,
                era_reader_adapter_type: None,
                era_reader_adapter_params: None,
                protocol_configuration_reader_adapter_config: None,
                ..full_guess()
            },
        );

        for key in [
            AGGREGATOR_ENDPOINT,
            ERA_READER_ADAPTER_TYPE,
            ERA_READER_ADAPTER_PARAMS,
            PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
        ] {
            assert_eq!(None, store.get(key), "for {key}");
        }
        assert_eq!(guessed("60000"), store.get(RUN_INTERVAL).cloned());
    }

    #[test]
    fn replaces_previously_guessed_values() {
        let mut store = Store::default();
        store.set(RUN_INTERVAL, "20000", Origin::Guessed);

        let store = apply_guess(store, &full_guess());

        assert_eq!(guessed("60000"), store.get(RUN_INTERVAL).cloned());
    }

    #[test]
    fn keeps_user_values() {
        let mut store = Store::default();
        store.set(
            AGGREGATOR_ENDPOINT,
            "https://my-aggregator.example.com",
            Origin::User,
        );

        let store = apply_guess(store, &full_guess());

        assert_eq!(
            Some(Entry {
                value: "https://my-aggregator.example.com".to_string(),
                origin: Origin::User,
            }),
            store.get(AGGREGATOR_ENDPOINT).cloned()
        );
        assert_eq!(guessed("60000"), store.get(RUN_INTERVAL).cloned());
    }

    #[test]
    fn keeps_discovered_values() {
        let mut store = Store::default();
        store.set(DATA_STORES_DIRECTORY, "/data/mithril", Origin::Discovered);

        let store = apply_guess(store, &full_guess());

        assert_eq!(
            discovered("/data/mithril"),
            store.get(DATA_STORES_DIRECTORY).cloned()
        );
        assert_eq!(guessed("60000"), store.get(RUN_INTERVAL).cloned());
    }

    #[test]
    fn guessed_keys_all_belong_to_the_signer_schema() {
        let store = apply_guess(Store::default(), &full_guess());

        let mut schema_only = Store::default();
        for spec in signer_schema() {
            if let Some(entry) = store.get(spec.key) {
                schema_only.set(spec.key, &entry.value, entry.origin);
            }
        }

        assert_eq!(schema_only, store);
    }
}
