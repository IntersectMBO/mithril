//! Mapping between the discovered and guessed facts and the store of the signer setup

use std::net::IpAddr;
use std::path::Path;

use crate::discovery::cardano::{CardanoDiscovery, NodeRole};
use crate::guessing::{CardanoNetwork, SignerGuessedConfig};
use crate::setups::signer::{
    AGGREGATOR_ENDPOINT, CARDANO_NODE_SOCKET_PATH, CARDANO_SHELLEY_GENESIS_FILE, DB_DIRECTORY,
    DEFAULT_DMQ_PORT, DMQ_HOST_ADDR, DMQ_NETWORK_MAGIC, DMQ_RELAY_PEERS, DMQ_VERSION,
    ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_TYPE, INSTALL_DMQ, KES_SECRET_KEY_PATH, NETWORK,
    NETWORK_MAGIC, OPERATIONAL_CERTIFICATE_PATH, PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
    RUN_INTERVAL, SERVICE_USER, STORE_RETENTION_LIMIT,
};
use crate::store::{Origin, Store};

/// Keys of the store values the signer values are guessed from: the Cardano network
///
/// See [SignerStore::network_from_store].
pub const SIGNER_GUESS_KEYS: [&str; 2] = [NETWORK, NETWORK_MAGIC];

/// Store operations of the signer setup: mapping of the discovered and guessed facts to the
/// signer values
pub trait SignerStore: Sized {
    /// Store holding the facts discovered about the Cardano node, as [Origin::Discovered] values
    ///
    /// A fact that was not discovered leaves its key unset. The DMQ node is set up beside a block
    /// producer only: a relay sets `install_dmq` to `false`, and has no DMQ host address or relay
    /// peers.
    fn from_discovery(discovery: &CardanoDiscovery) -> Self;

    /// Cardano network of the store, read from its network magic, or from its network name when the
    /// magic is not set or is not a number
    ///
    /// A network name set by the user is preferred over a magic that is not, so that changing the
    /// network in the review is not overridden by the discovered magic.
    ///
    /// `None` when neither gives a network, ie: a `private` network without its magic.
    fn network_from_store(&self) -> Option<CardanoNetwork>;

    /// Store with the network name and magic linked: the one set by the user gives the other, as an
    /// [Origin::Guessed] value
    ///
    /// A `private` name does not give a magic: it unsets a magic of a known network, which would
    /// contradict it, and keeps a magic of a private network. A magic that is not a known network
    /// gives the `private` name. A store without a usable user value is kept: the review demotes the
    /// user value of the other key when one is changed, see [SIGNER_GUESS_KEYS].
    fn link_network(self) -> Self;

    /// Store with the guessed values written as [Origin::Guessed] values
    ///
    /// A guessed value is written only on a key that is unset, already guessed or set to its default,
    /// so that the discovered and user values are kept. A value that can't be guessed unsets a previously guessed
    /// value, so that a value guessed for another network is not kept.
    ///
    /// `install_dmq` is guessed `false` for a network without DMQ network (private).
    fn apply_guess(self, guess: &SignerGuessedConfig) -> Self;

    /// Store without the values written by [Self::apply_guess] as [Origin::Guessed] values
    ///
    /// Used when no network can be read, so that no value guessed for the previous network is kept.
    /// The discovered and user values are kept. `install_dmq` is guessed `false`, since there is
    /// no DMQ network either.
    fn clear_guess(self) -> Self;
}

impl SignerStore for Store {
    fn from_discovery(discovery: &CardanoDiscovery) -> Self {
        let path_value = |path: &Option<_>| path.as_deref().map(|p: &Path| p.display().to_string());
        let facts = [
            (SERVICE_USER, discovery.service_user.clone()),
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
            (
                CARDANO_SHELLEY_GENESIS_FILE,
                path_value(&discovery.shelley_genesis_file),
            ),
        ];
        let dmq_facts = match discovery.role {
            NodeRole::BlockProducer => vec![
                (DMQ_HOST_ADDR, dmq_host_addr(discovery)),
                (DMQ_RELAY_PEERS, dmq_relay_peers(discovery)),
            ],
            // Naive deployment, beside a relay: the setup installs the DMQ node of a block
            // producer only
            NodeRole::Relay => vec![(INSTALL_DMQ, Some("false".to_string()))],
        };

        let mut store = Store::default();
        for (key, value) in facts.into_iter().chain(dmq_facts) {
            if let Some(value) = value {
                store.set(key, &value, Origin::Discovered);
            }
        }

        store
    }

    fn network_from_store(&self) -> Option<CardanoNetwork> {
        let entry = |key| self.get(key);
        let from_magic = entry(NETWORK_MAGIC)
            .and_then(|magic| magic.value.trim().parse().ok())
            .map(CardanoNetwork::from_magic);
        let from_name =
            entry(NETWORK).and_then(|name| CardanoNetwork::from_name(name.value.trim()));

        let is_user_value = |key| entry(key).is_some_and(|entry| entry.origin == Origin::User);
        if is_user_value(NETWORK) && !is_user_value(NETWORK_MAGIC) && from_name.is_some() {
            return from_name;
        }

        from_magic.or(from_name)
    }

    fn link_network(mut self) -> Self {
        let user_value = |key| {
            self.get(key)
                .filter(|entry| entry.origin == Origin::User)
                .map(|entry| entry.value.trim().to_string())
        };

        if let Some(magic) = user_value(NETWORK_MAGIC) {
            if let Ok(magic) = magic.parse() {
                let name = CardanoNetwork::from_magic(magic).name();
                self.set(NETWORK, name, Origin::Guessed);
            }
        } else if let Some(name) = user_value(NETWORK) {
            if let Some(network) = CardanoNetwork::from_name(&name) {
                self.set(NETWORK_MAGIC, &network.magic().to_string(), Origin::Guessed);
            } else if name.eq_ignore_ascii_case(CardanoNetwork::Private(0).name())
                && !magic_is_private(&self)
            {
                self.unset(NETWORK_MAGIC);
            }
        }

        self
    }

    fn apply_guess(mut self, guess: &SignerGuessedConfig) -> Self {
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
                STORE_RETENTION_LIMIT,
                Some(guess.store_retention_limit.to_string()),
            ),
            (RUN_INTERVAL, Some(guess.run_interval.to_string())),
            (DMQ_VERSION, guess.dmq_version.clone()),
            (
                DMQ_NETWORK_MAGIC,
                guess.dmq_network_magic.map(|magic| magic.to_string()),
            ),
            // A network without DMQ network (private) can't have a DMQ node; otherwise the
            // key is unset, so that its default applies
            (
                INSTALL_DMQ,
                guess.dmq_network_magic.is_none().then(|| "false".to_string()),
            ),
        ];

        for (key, value) in values {
            if !is_replaceable_by_a_guess(&self, key) {
                continue;
            }
            match value {
                Some(value) => self.set(key, &value, Origin::Guessed),
                None => self.unset(key),
            }
        }

        self
    }

    fn clear_guess(mut self) -> Self {
        for key in GUESSED_KEYS {
            if self.get(key).is_some_and(|entry| entry.origin == Origin::Guessed) {
                self.unset(key);
            }
        }
        // Without a network, there is no DMQ network either
        if is_replaceable_by_a_guess(&self, INSTALL_DMQ) {
            self.set(INSTALL_DMQ, "false", Origin::Guessed);
        }

        self
    }
}

/// Whether a guessed value can be written on the key: it is unset, already guessed or set to its
/// default
fn is_replaceable_by_a_guess(store: &Store, key: &str) -> bool {
    store
        .get(key)
        .is_none_or(|entry| matches!(entry.origin, Origin::Guessed | Origin::Default))
}

/// Address the DMQ node of the block producer listens on: the one of the Cardano node
///
/// `None` when the Cardano node listens on every interface (no `--host-addr`, or an unspecified
/// address such as `0.0.0.0`): the internal address of the machine can't be known.
fn dmq_host_addr(discovery: &CardanoDiscovery) -> Option<String> {
    discovery
        .host_addr
        .as_deref()
        .map(str::trim)
        .filter(|addr| !addr.parse::<IpAddr>().is_ok_and(|ip| ip.is_unspecified()))
        .map(str::to_string)
}

/// DMQ nodes of the relays of the block producer: the addresses of its pool peers, on the
/// default DMQ port, since the DMQ node of a relay listens on its own port
///
/// `None` when the block producer has no pool peer.
fn dmq_relay_peers(discovery: &CardanoDiscovery) -> Option<String> {
    let mut addresses: Vec<&str> = Vec::new();
    for peer in &discovery.pool_peers {
        if !addresses.contains(&peer.address.as_str()) {
            addresses.push(&peer.address);
        }
    }

    (!addresses.is_empty()).then(|| {
        addresses
            .iter()
            .map(|address| format!("{address}:{DEFAULT_DMQ_PORT}"))
            .collect::<Vec<_>>()
            .join(",")
    })
}

/// Whether the network magic of the store is the one of a private network
fn magic_is_private(store: &Store) -> bool {
    store
        .get(NETWORK_MAGIC)
        .and_then(|magic| magic.value.trim().parse().ok())
        .is_some_and(|magic| {
            matches!(
                CardanoNetwork::from_magic(magic),
                CardanoNetwork::Private(_)
            )
        })
}

/// Keys of the values written by [SignerStore::apply_guess]
const GUESSED_KEYS: [&str; 9] = [
    AGGREGATOR_ENDPOINT,
    ERA_READER_ADAPTER_TYPE,
    ERA_READER_ADAPTER_PARAMS,
    PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
    STORE_RETENTION_LIMIT,
    RUN_INTERVAL,
    INSTALL_DMQ,
    DMQ_VERSION,
    DMQ_NETWORK_MAGIC,
];

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::discovery::cardano::Peer;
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
    fn maps_the_service_user() {
        let store = Store::from_discovery(&CardanoDiscovery {
            service_user: Some("cardano".to_string()),
            ..CardanoDiscovery::dummy()
        });

        assert_eq!(discovered("cardano"), store.get(SERVICE_USER).cloned());
    }

    #[test]
    fn maps_the_socket_path_and_database_dir() {
        let store = Store::from_discovery(&CardanoDiscovery {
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
        let store = Store::from_discovery(&CardanoDiscovery {
            network: Some(CardanoNetwork::Preview),
            ..CardanoDiscovery::dummy()
        });

        assert_eq!(discovered("preview"), store.get(NETWORK).cloned());
        assert_eq!(discovered("2"), store.get(NETWORK_MAGIC).cloned());
    }

    #[test]
    fn maps_the_kes_key_and_operational_certificate_paths() {
        let store = Store::from_discovery(&CardanoDiscovery {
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
    fn maps_the_shelley_genesis_file() {
        let store = Store::from_discovery(&CardanoDiscovery {
            shelley_genesis_file: Some(PathBuf::from("/cardano/config/shelley-genesis.json")),
            ..CardanoDiscovery::dummy()
        });

        assert_eq!(
            discovered("/cardano/config/shelley-genesis.json"),
            store.get(CARDANO_SHELLEY_GENESIS_FILE).cloned()
        );
    }

    fn peer(address: &str, port: u16) -> Peer {
        Peer {
            address: address.to_string(),
            port,
            advertised: None,
            trustable: None,
        }
    }

    mod dmq_facts {
        use super::*;

        /// Discovery of a block producer listening on an internal address, with two relays
        fn block_producer() -> CardanoDiscovery {
            CardanoDiscovery {
                role: NodeRole::BlockProducer,
                host_addr: Some("192.168.1.60".to_string()),
                pool_peers: vec![peer("192.168.1.30", 3001), peer("relay2.example.com", 3002)],
                ..CardanoDiscovery::dummy()
            }
        }

        #[test]
        fn a_block_producer_gives_the_dmq_host_address_and_relay_peers() {
            let store = Store::from_discovery(&block_producer());

            assert_eq!(
                discovered("192.168.1.60"),
                store.get(DMQ_HOST_ADDR).cloned()
            );
            assert_eq!(
                discovered("192.168.1.30:6161,relay2.example.com:6161"),
                store.get(DMQ_RELAY_PEERS).cloned()
            );
            // Left to its default
            assert_eq!(None, store.get(INSTALL_DMQ));
        }

        #[test]
        fn the_relay_peers_are_listed_once_per_address() {
            let store = Store::from_discovery(&CardanoDiscovery {
                pool_peers: vec![
                    peer("192.168.1.30", 3001),
                    peer("192.168.1.31", 3001),
                    peer("192.168.1.30", 3002),
                ],
                ..block_producer()
            });

            assert_eq!(
                discovered("192.168.1.30:6161,192.168.1.31:6161"),
                store.get(DMQ_RELAY_PEERS).cloned()
            );
        }

        #[test]
        fn a_block_producer_without_pool_peers_has_no_relay_peers() {
            let store = Store::from_discovery(&CardanoDiscovery {
                pool_peers: vec![],
                ..block_producer()
            });

            assert_eq!(None, store.get(DMQ_RELAY_PEERS));
        }

        #[test]
        fn a_block_producer_listening_on_every_interface_has_no_dmq_host_address() {
            for host_addr in [None, Some("0.0.0.0"), Some("::")] {
                let store = Store::from_discovery(&CardanoDiscovery {
                    host_addr: host_addr.map(str::to_string),
                    ..block_producer()
                });

                assert_eq!(None, store.get(DMQ_HOST_ADDR), "for {host_addr:?}");
            }
        }

        #[test]
        fn a_relay_does_not_install_the_dmq_node() {
            let store = Store::from_discovery(&CardanoDiscovery {
                role: NodeRole::Relay,
                ..block_producer()
            });

            assert_eq!(discovered("false"), store.get(INSTALL_DMQ).cloned());
            assert_eq!(None, store.get(DMQ_HOST_ADDR));
            assert_eq!(None, store.get(DMQ_RELAY_PEERS));
        }
    }

    #[test]
    fn discovered_keys_all_belong_to_the_signer_schema() {
        for role in [NodeRole::BlockProducer, NodeRole::Relay] {
            let store = Store::from_discovery(&CardanoDiscovery {
                role,
                socket_path: Some(PathBuf::from("/ipc/node.socket")),
                database_dir: Some(PathBuf::from("/cardano/db")),
                network: Some(CardanoNetwork::Preview),
                kes_key_path: Some(PathBuf::from("/cardano/keys/kes.skey")),
                operational_certificate_path: Some(PathBuf::from("/cardano/keys/node.cert")),
                shelley_genesis_file: Some(PathBuf::from("/cardano/config/shelley-genesis.json")),
                service_user: Some("cardano".to_string()),
                host_addr: Some("192.168.1.60".to_string()),
                pool_peers: vec![peer("192.168.1.30", 3001)],
                ..CardanoDiscovery::dummy()
            });

            let mut schema_only = Store::default();
            for spec in signer_schema() {
                if let Some(entry) = store.get(spec.key) {
                    schema_only.set(spec.key, &entry.value, entry.origin);
                }
            }

            assert_eq!(schema_only, store, "for {role:?}");
        }
    }

    #[test]
    fn leaves_undiscovered_facts_unset() {
        let store = Store::from_discovery(&CardanoDiscovery::dummy());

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
            store_with(&[(NETWORK, "preprod"), (NETWORK_MAGIC, "2")]).network_from_store()
        );
        assert_eq!(
            Some(CardanoNetwork::Private(4)),
            store_with(&[(NETWORK, "private"), (NETWORK_MAGIC, "4")]).network_from_store()
        );
    }

    #[test]
    fn network_from_store_falls_back_on_the_name() {
        assert_eq!(
            Some(CardanoNetwork::Preprod),
            store_with(&[(NETWORK, "preprod")]).network_from_store()
        );
        assert_eq!(
            Some(CardanoNetwork::Mainnet),
            store_with(&[(NETWORK, "mainnet"), (NETWORK_MAGIC, "not a number")])
                .network_from_store()
        );
    }

    #[test]
    fn network_from_store_prefers_a_user_name_over_a_discovered_magic() {
        let mut store = Store::default();
        store.set(NETWORK_MAGIC, "2", Origin::Discovered);
        store.set(NETWORK, "preprod", Origin::User);

        assert_eq!(Some(CardanoNetwork::Preprod), store.network_from_store());
    }

    #[test]
    fn network_from_store_prefers_a_user_magic_over_a_discovered_name() {
        let mut store = Store::default();
        store.set(NETWORK, "preview", Origin::Discovered);
        store.set(NETWORK_MAGIC, "4", Origin::User);

        assert_eq!(Some(CardanoNetwork::Private(4)), store.network_from_store());
    }

    #[test]
    fn network_from_store_falls_back_on_the_discovered_magic_when_the_user_name_is_private() {
        let mut store = Store::default();
        store.set(NETWORK_MAGIC, "4", Origin::Discovered);
        store.set(NETWORK, "private", Origin::User);

        assert_eq!(Some(CardanoNetwork::Private(4)), store.network_from_store());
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
                store_with(values).network_from_store(),
                "for {values:?}"
            );
        }
    }

    mod link_network {
        use super::*;

        fn link(values: &[(&str, &str, Origin)]) -> Store {
            let mut store = Store::default();
            for (key, value, origin) in values {
                store.set(key, value, *origin);
            }

            store.link_network()
        }

        fn guessed(value: &str) -> Option<Entry> {
            Some(Entry {
                value: value.to_string(),
                origin: Origin::Guessed,
            })
        }

        #[test]
        fn sets_the_magic_of_a_known_network_name_set_by_the_user() {
            let store = link(&[
                (NETWORK, "preprod", Origin::User),
                (NETWORK_MAGIC, "2", Origin::Discovered),
            ]);

            assert_eq!(guessed("1"), store.get(NETWORK_MAGIC).cloned());
        }

        #[test]
        fn unsets_the_magic_of_a_known_network_when_the_user_sets_a_private_network_name() {
            for origin in [Origin::Discovered, Origin::Guessed, Origin::Default] {
                let store =
                    link(&[(NETWORK, "private", Origin::User), (NETWORK_MAGIC, "2", origin)]);

                assert_eq!(None, store.get(NETWORK_MAGIC), "for {origin:?}");
            }
        }

        #[test]
        fn unsets_a_magic_that_is_not_a_number_when_the_user_sets_a_private_network_name() {
            let store = link(&[
                (NETWORK, "Private", Origin::User),
                (NETWORK_MAGIC, "not a number", Origin::Discovered),
            ]);

            assert_eq!(None, store.get(NETWORK_MAGIC));
        }

        #[test]
        fn keeps_the_magic_of_a_private_network_when_the_user_sets_a_private_network_name() {
            let store = link(&[
                (NETWORK, "private", Origin::User),
                (NETWORK_MAGIC, "4", Origin::Discovered),
            ]);

            assert_eq!(discovered("4"), store.get(NETWORK_MAGIC).cloned());
        }

        #[test]
        fn sets_the_name_of_a_known_magic_set_by_the_user() {
            let store = link(&[
                (NETWORK, "preprod", Origin::Discovered),
                (NETWORK_MAGIC, "2", Origin::User),
            ]);

            assert_eq!(guessed("preview"), store.get(NETWORK).cloned());
        }

        #[test]
        fn sets_a_private_name_for_an_unknown_magic_set_by_the_user() {
            let store = link(&[
                (NETWORK, "preprod", Origin::Discovered),
                (NETWORK_MAGIC, "4", Origin::User),
            ]);

            assert_eq!(guessed("private"), store.get(NETWORK).cloned());
        }

        #[test]
        fn sets_the_counterpart_when_it_is_unset() {
            let store = link(&[(NETWORK, "preview", Origin::User)]);

            assert_eq!(guessed("2"), store.get(NETWORK_MAGIC).cloned());
        }

        #[test]
        fn keeps_the_store_without_a_usable_user_value() {
            for values in [
                &[
                    (NETWORK, "preprod", Origin::Discovered),
                    (NETWORK_MAGIC, "2", Origin::Discovered),
                ][..],
                &[
                    (NETWORK, "preprod", Origin::Discovered),
                    (NETWORK_MAGIC, "not a number", Origin::User),
                ][..],
                &[
                    (NETWORK, "unknown", Origin::User),
                    (NETWORK_MAGIC, "2", Origin::Discovered),
                ][..],
            ] {
                let mut expected = Store::default();
                for (key, value, origin) in values {
                    expected.set(key, value, *origin);
                }

                assert_eq!(expected, link(values), "for {values:?}");
            }
        }
    }

    fn full_guess() -> SignerGuessedConfig {
        SignerGuessedConfig {
            aggregator_endpoint: Some("https://aggregator.example.com/aggregator".to_string()),
            era_reader_adapter_type: Some("cardano-chain".to_string()),
            era_reader_adapter_params: Some(r#"{"address":"addr_era"}"#.to_string()),
            protocol_configuration_reader_adapter_config: Some(
                r#"{"type":"cardano-chain"}"#.to_string(),
            ),
            store_retention_limit: 5,
            run_interval: 60000,
            // Not the schema default, so that replacing the default is seen
            dmq_version: Some("0.9.1.0".to_string()),
            dmq_network_magic: Some(2147483650),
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
        let store = Store::default().apply_guess(&full_guess());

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
            (STORE_RETENTION_LIMIT, "5"),
            (RUN_INTERVAL, "60000"),
            (DMQ_VERSION, "0.9.1.0"),
            (DMQ_NETWORK_MAGIC, "2147483650"),
        ] {
            assert_eq!(guessed(value), store.get(key).cloned(), "for {key}");
        }
    }

    #[test]
    fn leaves_none_values_unset() {
        let store = Store::default().apply_guess(&SignerGuessedConfig {
            aggregator_endpoint: None,
            era_reader_adapter_type: None,
            era_reader_adapter_params: None,
            protocol_configuration_reader_adapter_config: None,
            dmq_version: None,
            dmq_network_magic: None,
            ..full_guess()
        });

        for key in [
            AGGREGATOR_ENDPOINT,
            ERA_READER_ADAPTER_TYPE,
            ERA_READER_ADAPTER_PARAMS,
            PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
            DMQ_VERSION,
            DMQ_NETWORK_MAGIC,
        ] {
            assert_eq!(None, store.get(key), "for {key}");
        }
        assert_eq!(guessed("60000"), store.get(RUN_INTERVAL).cloned());
    }

    #[test]
    fn replaces_previously_guessed_values() {
        let mut store = Store::default();
        store.set(RUN_INTERVAL, "20000", Origin::Guessed);

        let store = store.apply_guess(&full_guess());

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

        let store = store.apply_guess(&full_guess());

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
    fn unsets_previously_guessed_values_missing_from_the_guess() {
        let mut store = Store::default();
        store.set(
            AGGREGATOR_ENDPOINT,
            "https://aggregator.preview.example.com",
            Origin::Guessed,
        );

        let store = store.apply_guess(&SignerGuessedConfig {
            aggregator_endpoint: None,
            ..full_guess()
        });

        assert_eq!(None, store.get(AGGREGATOR_ENDPOINT));
    }

    #[test]
    fn keeps_user_values_missing_from_the_guess() {
        let mut store = Store::default();
        store.set(
            AGGREGATOR_ENDPOINT,
            "https://my-aggregator.example.com",
            Origin::User,
        );

        let store = store.apply_guess(&SignerGuessedConfig {
            aggregator_endpoint: None,
            ..full_guess()
        });

        assert_eq!(
            Some(Origin::User),
            store.get(AGGREGATOR_ENDPOINT).map(|entry| entry.origin)
        );
    }

    #[test]
    fn keeps_discovered_values() {
        let mut store = Store::default();
        store.set(STORE_RETENTION_LIMIT, "10", Origin::Discovered);

        let store = store.apply_guess(&full_guess());

        assert_eq!(discovered("10"), store.get(STORE_RETENTION_LIMIT).cloned());
        assert_eq!(guessed("60000"), store.get(RUN_INTERVAL).cloned());
    }

    #[test]
    fn replaces_default_values() {
        let mut store = Store::default();
        store.set(RUN_INTERVAL, "30000", Origin::Default);

        let store = store.apply_guess(&full_guess());

        assert_eq!(guessed("60000"), store.get(RUN_INTERVAL).cloned());
    }

    #[test]
    fn replaces_the_default_dmq_version_with_the_guessed_one() {
        let mut store = Store::default();
        store.set(DMQ_VERSION, "0.8.0.0", Origin::Default);

        let store = store.apply_guess(&full_guess());

        assert_eq!(guessed("0.9.1.0"), store.get(DMQ_VERSION).cloned());
    }

    #[test]
    fn unsets_the_dmq_values_guessed_for_a_network_without_dmq() {
        let preview = Store::default().apply_guess(&full_guess());

        let private = preview.apply_guess(&SignerGuessedConfig {
            dmq_version: None,
            dmq_network_magic: None,
            ..full_guess()
        });

        assert_eq!(None, private.get(DMQ_VERSION));
        assert_eq!(None, private.get(DMQ_NETWORK_MAGIC));
    }

    #[test]
    fn keeps_the_dmq_values_set_by_the_user() {
        let mut store = Store::default();
        store.set(DMQ_VERSION, "0.7.0.0", Origin::User);
        store.set(DMQ_NETWORK_MAGIC, "42", Origin::User);

        let store = store.apply_guess(&full_guess());

        assert_eq!(
            (Some(Origin::User), Some(Origin::User)),
            (
                store.get(DMQ_VERSION).map(|entry| entry.origin),
                store.get(DMQ_NETWORK_MAGIC).map(|entry| entry.origin)
            )
        );
        assert_eq!(
            Some("0.7.0.0"),
            store.get(DMQ_VERSION).map(|entry| entry.value.as_str())
        );
    }

    #[test]
    fn guessed_keys_all_belong_to_the_signer_schema() {
        let store = Store::default().apply_guess(&full_guess());

        let mut schema_only = Store::default();
        for spec in signer_schema() {
            if let Some(entry) = store.get(spec.key) {
                schema_only.set(spec.key, &entry.value, entry.origin);
            }
        }

        assert_eq!(schema_only, store);
    }

    mod install_dmq {
        use super::*;

        /// Guess for a network without DMQ network (private)
        fn guess_without_dmq() -> SignerGuessedConfig {
            SignerGuessedConfig {
                dmq_version: None,
                dmq_network_magic: None,
                ..full_guess()
            }
        }

        fn store_with_install_dmq(value: &str, origin: Origin) -> Store {
            let mut store = Store::default();
            store.set(INSTALL_DMQ, value, origin);
            store
        }

        fn entry(store: &Store) -> Option<(String, Origin)> {
            store
                .get(INSTALL_DMQ)
                .map(|entry| (entry.value.clone(), entry.origin))
        }

        #[test]
        fn is_left_to_its_default_for_a_network_with_dmq() {
            let store = store_with_install_dmq("true", Origin::Default);

            // Unset, so that the default applies again
            assert_eq!(None, entry(&store.apply_guess(&full_guess())));
        }

        #[test]
        fn is_false_for_a_network_without_dmq() {
            for store in [Store::default(), store_with_install_dmq("true", Origin::Default)] {
                assert_eq!(
                    Some(("false".to_string(), Origin::Guessed)),
                    entry(&store.apply_guess(&guess_without_dmq()))
                );
            }
        }

        #[test]
        fn goes_back_to_its_default_when_the_network_has_dmq_again() {
            let private = Store::default().apply_guess(&guess_without_dmq());

            let preview = private.apply_guess(&full_guess());

            assert_eq!(None, entry(&preview));
        }

        #[test]
        fn keeps_the_user_and_discovered_values() {
            for (value, origin) in [
                ("true", Origin::User),
                ("false", Origin::User),
                ("false", Origin::Discovered),
            ] {
                for guess in [full_guess(), guess_without_dmq()] {
                    let store = store_with_install_dmq(value, origin).apply_guess(&guess);

                    assert_eq!(
                        Some((value.to_string(), origin)),
                        entry(&store),
                        "for {value} {origin:?}"
                    );
                    assert_eq!(
                        Some((value.to_string(), origin)),
                        entry(&store.clear_guess()),
                        "for {value} {origin:?} after clear_guess"
                    );
                }
            }
        }

        #[test]
        fn is_false_without_network() {
            for store in [
                Store::default(),
                store_with_install_dmq("true", Origin::Default),
                Store::default().apply_guess(&full_guess()),
            ] {
                assert_eq!(
                    Some(("false".to_string(), Origin::Guessed)),
                    entry(&store.clear_guess())
                );
            }
        }
    }

    #[test]
    fn clear_guess_unsets_every_value_written_by_apply_guess_but_does_not_install_dmq() {
        let store = Store::default().apply_guess(&full_guess());

        let mut expected = Store::default();
        expected.set(INSTALL_DMQ, "false", Origin::Guessed);
        assert_eq!(expected, store.clear_guess());
    }

    #[test]
    fn clear_guess_keeps_the_discovered_and_user_values() {
        let mut store = Store::default();
        store.set(
            AGGREGATOR_ENDPOINT,
            "https://my-aggregator.example.com",
            Origin::User,
        );
        store.set(RUN_INTERVAL, "30000", Origin::Discovered);
        store.set(INSTALL_DMQ, "true", Origin::User);
        let expected = store.clone();

        assert_eq!(expected, store.clear_guess());
    }
}
