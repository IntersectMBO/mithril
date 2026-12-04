//! Mapping between the discovered and guessed facts and the store of the signer setup

use std::path::Path;

use crate::discovery::cardano::CardanoDiscovery;
use crate::guessing::CardanoNetwork;
use crate::setups::signer::{
    CARDANO_NODE_SOCKET_PATH, DB_DIRECTORY, KES_SECRET_KEY_PATH, NETWORK, NETWORK_MAGIC,
    OPERATIONAL_CERTIFICATE_PATH,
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
}
