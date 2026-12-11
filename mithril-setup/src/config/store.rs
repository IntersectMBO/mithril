//! Store

use std::collections::BTreeMap;

use crate::{
    guessing::{CardanoNetwork, SignerGuessedConfig},
    setups::signer::{
        AGGREGATOR_ENDPOINT, ERA_READER_ADAPTER_PARAMS, ERA_READER_ADAPTER_TYPE, NETWORK,
        NETWORK_MAGIC, PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG, RUN_INTERVAL,
        STORE_RETENTION_LIMIT,
    },
};

/// Keys of the values written by [apply_guess]
const GUESSED_KEYS: [&str; 6] = [
    AGGREGATOR_ENDPOINT,
    ERA_READER_ADAPTER_TYPE,
    ERA_READER_ADAPTER_PARAMS,
    PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG,
    STORE_RETENTION_LIMIT,
    RUN_INTERVAL,
];

/// Where a configuration value comes from
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Default value of the field, given by its spec
    Default,

    /// Read from the environment
    Discovered,

    /// Deduced from other values
    Guessed,

    /// Entered by the user
    User,
}

/// A configuration value with its origin
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Raw value
    pub value: String,

    /// Where the value comes from
    pub origin: Origin,
}

/// Configuration values indexed by key, an absent key means the value is unset
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Store {
    entries: BTreeMap<String, Entry>,
}

impl Store {
    /// Get the entry of the given key, if set
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.get(key)
    }

    /// Set the value of the given key with its origin, replacing any previous entry
    pub fn set(&mut self, key: &str, value: &str, origin: Origin) {
        self.entries.insert(
            key.to_string(),
            Entry {
                value: value.to_string(),
                origin,
            },
        );
    }

    /// Unset the value of the given key
    pub fn unset(&mut self, key: &str) {
        self.entries.remove(key);
    }

    /// Cardano network of the store, read from its network magic, or from its network name when the
    /// magic is not set or is not a number
    ///
    /// A network name set by the user is preferred over a magic that is not, so that changing the
    /// network in the review is not overridden by the discovered magic.
    ///
    /// `None` when neither gives a network, ie: a `private` network without its magic.
    pub fn get_network(&self) -> Option<CardanoNetwork> {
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

    /// Store with the guessed values written as [Origin::Guessed] values
    ///
    /// A guessed value is written only on a key that is unset, already guessed or set to its default,
    /// so that the discovered and user values are kept. A value that can't be guessed unsets a previously guessed
    /// value, so that a value guessed for another network is not kept.
    pub fn apply_guess(mut self, guess: &SignerGuessedConfig) -> Self {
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
        ];

        for (key, value) in values {
            let replaceable = self
                .get(key)
                .is_none_or(|entry| matches!(entry.origin, Origin::Guessed | Origin::Default));
            if !replaceable {
                continue;
            }
            match value {
                Some(value) => self.set(key, &value, Origin::Guessed),
                None => self.unset(key),
            }
        }

        self
    }

    /// Store without the values written by [apply_guess] as [Origin::Guessed] values
    ///
    /// Used when no network can be read, so that no value guessed for the previous network is kept.
    /// The discovered and user values are kept.
    pub fn clear_guess(mut self) -> Self {
        for key in GUESSED_KEYS {
            if self.get(key).is_some_and(|entry| entry.origin == Origin::Guessed) {
                self.unset(key);
            }
        }

        self
    }

    /// Store with the network name and magic linked: the one set by the user gives the other, as an
    /// [Origin::Guessed] value
    ///
    /// A `private` name does not give a magic: it unsets a magic of a known network, which would
    /// contradict it, and keeps a magic of a private network. A magic that is not a known network
    /// gives the `private` name. A store without a usable user value is kept: the review demotes the
    /// user value of the other key when one is changed, see [SIGNER_GUESS_KEYS].
    pub fn link_network(mut self) -> Self {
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
                && !self.is_magic_id_private()
            {
                self.unset(NETWORK_MAGIC);
            }
        }

        self
    }

    /// Whether the network magic of the store is the one of a private network
    fn is_magic_id_private(&self) -> bool {
        self.get(NETWORK_MAGIC)
            .and_then(|magic| magic.value.trim().parse().ok())
            .is_some_and(|magic| {
                matches!(
                    CardanoNetwork::from_magic(magic),
                    CardanoNetwork::Private(_)
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn discovered(value: &str) -> Option<Entry> {
        Some(Entry {
            value: value.to_string(),
            origin: Origin::Discovered,
        })
    }

    #[test]
    fn get_returns_none_when_key_is_unset() {
        let store = Store::default();

        assert_eq!(None, store.get("network"));
    }

    #[test]
    fn get_returns_the_entry_previously_set() {
        let mut store = Store::default();

        store.set("network", "preview", Origin::Guessed);

        assert_eq!(
            Some(&Entry {
                value: "preview".to_string(),
                origin: Origin::Guessed
            }),
            store.get("network")
        );
    }

    #[test]
    fn set_replaces_the_previous_entry() {
        let mut store = Store::default();
        store.set("network", "preview", Origin::Guessed);

        store.set("network", "preprod", Origin::User);

        assert_eq!(
            Some(&Entry {
                value: "preprod".to_string(),
                origin: Origin::User
            }),
            store.get("network")
        );
    }

    #[test]
    fn unset_removes_the_entry() {
        let mut store = Store::default();
        store.set("network", "preview", Origin::Guessed);

        store.unset("network");

        assert_eq!(None, store.get("network"));
    }

    #[test]
    fn unset_an_absent_key_does_nothing() {
        let mut store = Store::default();

        store.unset("network");

        assert_eq!(Store::default(), store);
    }

    mod get_network {
        use super::*;

        fn store_with(values: &[(&str, &str)]) -> Store {
            let mut store = Store::default();
            for (key, value) in values {
                store.set(key, value, Origin::User);
            }
            store
        }

        #[test]
        fn get_network_prefers_the_magic() {
            assert_eq!(
                Some(CardanoNetwork::Preview),
                store_with(&[(NETWORK, "preprod"), (NETWORK_MAGIC, "2")]).get_network()
            );
            assert_eq!(
                Some(CardanoNetwork::Private(4)),
                store_with(&[(NETWORK, "private"), (NETWORK_MAGIC, "4")]).get_network()
            );
        }

        #[test]
        fn get_network_falls_back_on_the_name() {
            assert_eq!(
                Some(CardanoNetwork::Preprod),
                store_with(&[(NETWORK, "preprod")]).get_network()
            );
            assert_eq!(
                Some(CardanoNetwork::Mainnet),
                store_with(&[(NETWORK, "mainnet"), (NETWORK_MAGIC, "not a number")]).get_network()
            );
        }

        #[test]
        fn get_network_prefers_a_user_name_over_a_discovered_magic() {
            let mut store = Store::default();
            store.set(NETWORK_MAGIC, "2", Origin::Discovered);
            store.set(NETWORK, "preprod", Origin::User);

            assert_eq!(Some(CardanoNetwork::Preprod), store.get_network());
        }

        #[test]
        fn get_network_prefers_a_user_magic_over_a_discovered_name() {
            let mut store = Store::default();
            store.set(NETWORK, "preview", Origin::Discovered);
            store.set(NETWORK_MAGIC, "4", Origin::User);

            assert_eq!(Some(CardanoNetwork::Private(4)), store.get_network());
        }

        #[test]
        fn get_network_falls_back_on_the_discovered_magic_when_the_user_name_is_private() {
            let mut store = Store::default();
            store.set(NETWORK_MAGIC, "4", Origin::Discovered);
            store.set(NETWORK, "private", Origin::User);

            assert_eq!(Some(CardanoNetwork::Private(4)), store.get_network());
        }

        #[test]
        fn get_network_is_none_without_usable_value() {
            for values in [
                &[][..],
                &[(NETWORK, "private")][..],
                &[(NETWORK, "unknown"), (NETWORK_MAGIC, "-1")][..],
            ] {
                assert_eq!(None, store_with(values).get_network(), "for {values:?}");
            }
        }
    }

    mod apply_guess {

        use crate::setups::signer::signer_schema;

        use super::*;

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
                ..full_guess()
            });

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

            let store = Store::default().apply_guess(&full_guess());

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
        let expected = store.clone();

        assert_eq!(expected, store.clear_guess());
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
}
