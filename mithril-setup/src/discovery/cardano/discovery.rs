//! Facts discovered about the Cardano node

use std::path::{Path, PathBuf};

use crate::discovery::cardano::Peer;
use crate::guessing::CardanoNetwork;
use crate::setups::signer::{
    CARDANO_NODE_SOCKET_PATH, DB_DIRECTORY, KES_SECRET_KEY_PATH, NETWORK, NETWORK_MAGIC,
    OPERATIONAL_CERTIFICATE_PATH,
};
use crate::store::{Origin, Store};

/// Facts discovered about the Cardano node selected on the machine
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardanoDiscovery {
    /// The selected node instance
    pub node: NodeInstance,

    /// Role of the selected node
    pub role: NodeRole,

    /// Path of the node socket
    pub socket_path: Option<PathBuf>,

    /// Directory of the node database
    pub database_dir: Option<PathBuf>,

    /// Path of the node configuration file
    pub config_file: Option<PathBuf>,

    /// Path of the node topology file
    pub topology_file: Option<PathBuf>,

    /// Path of the Shelley genesis file, read from the node configuration file
    pub shelley_genesis_file: Option<PathBuf>,

    /// Cardano network the node runs on, identified by the magic of the Shelley genesis
    pub network: Option<CardanoNetwork>,

    /// Peers the node always stays connected to, read from its topology file
    ///
    /// When the role is [NodeRole::BlockProducer], these are the relays of the pool. When the
    /// role is [NodeRole::Relay], these are the block producer and the sibling relays.
    pub pool_peers: Vec<Peer>,

    /// Path of the KES secret key
    pub kes_key_path: Option<PathBuf>,

    /// Path of the operational certificate
    pub operational_certificate_path: Option<PathBuf>,

    /// Socket of the KES agent providing the KES key and operational certificate to the node
    pub kes_agent_socket: Option<PathBuf>,

    /// Path of the bulk credentials file holding the node credentials
    pub bulk_credentials_file: Option<PathBuf>,

    /// Name of the user running the node
    pub service_user: Option<String>,
}

impl CardanoDiscovery {
    /// Store holding the facts discovered about the Cardano node, as [Origin::Discovered] values
    ///
    /// A fact that was not discovered leaves its key unset.
    pub fn discovered_store(self) -> Store {
        let path_value = |path: &Option<_>| path.as_deref().map(|p: &Path| p.display().to_string());
        let facts = [
            (CARDANO_NODE_SOCKET_PATH, path_value(&self.socket_path)),
            (DB_DIRECTORY, path_value(&self.database_dir)),
            (NETWORK, self.network.map(|n| n.name().to_string())),
            (NETWORK_MAGIC, self.network.map(|n| n.magic().to_string())),
            (KES_SECRET_KEY_PATH, path_value(&self.kes_key_path)),
            (
                OPERATIONAL_CERTIFICATE_PATH,
                path_value(&self.operational_certificate_path),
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
}

/// Role of the node selected on the machine
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeRole {
    /// A node started with its block producing credentials
    BlockProducer,

    /// A node started without block producing credentials
    ///
    /// It is selected only when it is the only node running on the machine, ie: the relay of a
    /// naive deployment where the signer runs beside a relay (test networks only).
    Relay,
}

/// A running Cardano node instance
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeInstance {
    /// Process identifier of the node
    pub pid: u32,
}

#[cfg(test)]
impl CardanoDiscovery {
    /// A discovery of a block producer node where no fact was discovered
    pub(crate) fn dummy() -> Self {
        Self {
            node: NodeInstance { pid: 1 },
            role: NodeRole::BlockProducer,
            socket_path: None,
            database_dir: None,
            config_file: None,
            topology_file: None,
            shelley_genesis_file: None,
            network: None,
            pool_peers: vec![],
            kes_key_path: None,
            operational_certificate_path: None,
            kes_agent_socket: None,
            bulk_credentials_file: None,
            service_user: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::guessing::CardanoNetwork;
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
        let store = CardanoDiscovery {
            socket_path: Some(PathBuf::from("/ipc/node.socket")),
            database_dir: Some(PathBuf::from("/cardano/db")),
            ..CardanoDiscovery::dummy()
        }
        .discovered_store();

        assert_eq!(
            discovered("/ipc/node.socket"),
            store.get(CARDANO_NODE_SOCKET_PATH).cloned()
        );
        assert_eq!(discovered("/cardano/db"), store.get(DB_DIRECTORY).cloned());
    }

    #[test]
    fn maps_the_network_name_and_magic() {
        let store = CardanoDiscovery {
            network: Some(CardanoNetwork::Preview),
            ..CardanoDiscovery::dummy()
        }
        .discovered_store();

        assert_eq!(discovered("preview"), store.get(NETWORK).cloned());
        assert_eq!(discovered("2"), store.get(NETWORK_MAGIC).cloned());
    }

    #[test]
    fn maps_the_kes_key_and_operational_certificate_paths() {
        let store = CardanoDiscovery {
            kes_key_path: Some(PathBuf::from("/cardano/keys/kes.skey")),
            operational_certificate_path: Some(PathBuf::from("/cardano/keys/node.cert")),
            ..CardanoDiscovery::dummy()
        }
        .discovered_store();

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
        let store = CardanoDiscovery {
            socket_path: Some(PathBuf::from("/ipc/node.socket")),
            database_dir: Some(PathBuf::from("/cardano/db")),
            network: Some(CardanoNetwork::Preview),
            kes_key_path: Some(PathBuf::from("/cardano/keys/kes.skey")),
            operational_certificate_path: Some(PathBuf::from("/cardano/keys/node.cert")),
            ..CardanoDiscovery::dummy()
        }
        .discovered_store();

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
        let store = CardanoDiscovery::dummy().discovered_store();

        assert_eq!(Store::default(), store);
    }
}
