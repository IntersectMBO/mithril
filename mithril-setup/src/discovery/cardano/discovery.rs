//! Facts discovered about the Cardano node

use std::path::PathBuf;

use crate::discovery::cardano::Peer;
use crate::guessing::CardanoNetwork;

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

    /// Address the node listens on, given by `--host-addr`
    ///
    /// Unknown when the option is not given: the node then listens on every interface.
    pub host_addr: Option<String>,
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
            host_addr: None,
        }
    }
}
