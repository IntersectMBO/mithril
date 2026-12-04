//! Default runtime values of the signer, by Cardano network

use crate::guessing::CardanoNetwork;

/// Default runtime values of the signer on a Cardano network
///
/// No source of the repository gives them by network, they are decided here: the production
/// networks use the values advised by the signer operations guide, the local and private
/// networks use a shorter run interval for faster cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignerRuntimeDefaults {
    /// Directory of the signer stores (`DATA_STORES_DIRECTORY`)
    pub data_stores_directory: &'static str,

    /// Maximum number of epochs to keep in internal stores (`STORE_RETENTION_LIMIT`)
    pub store_retention_limit: u64,

    /// Interval in milliseconds between two runtime cycles of the signer (`RUN_INTERVAL`)
    pub run_interval: u64,

    /// Whether the signer exposes its metrics server (`ENABLE_METRICS_SERVER`)
    pub enable_metrics_server: bool,

    /// IP address the metrics server of the signer listens on (`METRICS_SERVER_IP`)
    pub metrics_server_ip: &'static str,
}

impl SignerRuntimeDefaults {
    const MAINNET: Self = Self {
        data_stores_directory: "/opt/mithril/stores",
        store_retention_limit: 5,
        run_interval: 60000,
        enable_metrics_server: true,
        metrics_server_ip: "0.0.0.0",
    };

    const PREPROD: Self = Self {
        data_stores_directory: "/opt/mithril/stores",
        store_retention_limit: 5,
        run_interval: 60000,
        enable_metrics_server: true,
        metrics_server_ip: "0.0.0.0",
    };

    const PREVIEW: Self = Self {
        data_stores_directory: "/opt/mithril/stores",
        store_retention_limit: 5,
        run_interval: 60000,
        enable_metrics_server: true,
        metrics_server_ip: "0.0.0.0",
    };

    const DEVNET: Self = Self {
        data_stores_directory: "/opt/mithril/stores",
        store_retention_limit: 5,
        run_interval: 20000,
        enable_metrics_server: true,
        metrics_server_ip: "0.0.0.0",
    };

    const PRIVATE: Self = Self {
        data_stores_directory: "/opt/mithril/stores",
        store_retention_limit: 5,
        run_interval: 20000,
        enable_metrics_server: true,
        metrics_server_ip: "0.0.0.0",
    };

    /// Default runtime values of the signer on the given Cardano network
    pub fn from_cardano_network(network: CardanoNetwork) -> Self {
        match network {
            CardanoNetwork::Mainnet => Self::MAINNET,
            CardanoNetwork::Preprod => Self::PREPROD,
            CardanoNetwork::Preview => Self::PREVIEW,
            CardanoNetwork::Devnet => Self::DEVNET,
            CardanoNetwork::Private(_) => Self::PRIVATE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_NETWORKS: [CardanoNetwork; 5] = [
        CardanoNetwork::Mainnet,
        CardanoNetwork::Preprod,
        CardanoNetwork::Preview,
        CardanoNetwork::Devnet,
        CardanoNetwork::Private(4),
    ];

    #[test]
    fn gives_the_data_stores_directory_of_each_network() {
        for network in ALL_NETWORKS {
            assert_eq!(
                "/opt/mithril/stores",
                SignerRuntimeDefaults::from_cardano_network(network).data_stores_directory,
                "for {network:?}"
            );
        }
    }

    #[test]
    fn gives_the_store_retention_limit_of_each_network() {
        for network in ALL_NETWORKS {
            assert_eq!(
                5,
                SignerRuntimeDefaults::from_cardano_network(network).store_retention_limit,
                "for {network:?}"
            );
        }
    }

    #[test]
    fn enables_the_metrics_server_on_each_network() {
        for network in ALL_NETWORKS {
            assert!(
                SignerRuntimeDefaults::from_cardano_network(network).enable_metrics_server,
                "for {network:?}"
            );
        }
    }

    #[test]
    fn gives_the_metrics_server_ip_of_each_network() {
        for network in ALL_NETWORKS {
            assert_eq!(
                "0.0.0.0",
                SignerRuntimeDefaults::from_cardano_network(network).metrics_server_ip,
                "for {network:?}"
            );
        }
    }

    #[test]
    fn gives_a_production_run_interval_to_the_public_networks() {
        for network in [
            CardanoNetwork::Mainnet,
            CardanoNetwork::Preprod,
            CardanoNetwork::Preview,
        ] {
            assert_eq!(
                60000,
                SignerRuntimeDefaults::from_cardano_network(network).run_interval,
                "for {network:?}"
            );
        }
    }

    #[test]
    fn gives_a_shorter_run_interval_to_the_local_and_private_networks() {
        for network in [CardanoNetwork::Devnet, CardanoNetwork::Private(4)] {
            assert_eq!(
                20000,
                SignerRuntimeDefaults::from_cardano_network(network).run_interval,
                "for {network:?}"
            );
        }
    }
}
