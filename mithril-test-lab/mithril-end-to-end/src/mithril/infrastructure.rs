use anyhow::Context;
use serde::{Deserialize, Serialize};
use slog_scope::info;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

use mithril_cardano_node_chain::chain_observer::{ChainObserver, PallasChainObserver};
use mithril_common::entities::{
    CardanoBlocksTransactionsSigningConfig, CardanoTransactionsSigningConfig, Epoch, PartyId,
    ProtocolParameters,
};
use mithril_common::messages::SignedEntityTypeDiscriminantsMessage;
use mithril_common::{CardanoNetwork, StdResult};

use crate::mithril::relay_signer::RelaySignerConfiguration;
use crate::toolkit::ScenarioToolkit;
use crate::utils::NodeVersion;
use crate::{
    AggregateSignatureType, Aggregator, AggregatorConfig, Client, DEVNET_MAGIC_ID, Devnet,
    DmqNodeFlavor, EraMarkersDatumFormat, FullNode, GenesisKeys, IPNS_KEY_NAME_FOR_SNAPSHOT,
    IpfsDevnet, KuboNode, PoolNode, RelayAggregator, RelayPassive, RelaySigner, Signer,
};

use super::signer::SignerConfig;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ProtocolConfiguration {
    pub epoch: Epoch,
    pub protocol_parameters: ProtocolParameters,
    pub cardano_transaction_signing_config: Option<CardanoTransactionsSigningConfig>,
    pub cardano_blocks_transactions_signing_config: Option<CardanoBlocksTransactionsSigningConfig>,
    pub enabled_signed_entity_types: BTreeSet<SignedEntityTypeDiscriminantsMessage>,
}

pub struct MithrilInfrastructureConfig {
    pub number_of_aggregators: u8,
    pub number_of_signers: u8,
    pub server_port: u64,
    pub devnet: Devnet,
    pub ipfs_devnet: Option<IpfsDevnet>,
    pub work_dir: PathBuf,
    pub store_dir: PathBuf,
    pub artifacts_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub cardano_node_version: semver::Version,
    pub cardano_hard_fork_latest_era_at_epoch: u16,
    pub use_leios: bool,
    pub mithril_run_interval: u32,
    pub mithril_era: String,
    pub mithril_era_reader_adapter: String,
    pub protocol_configuration_reader_adapter: String,
    pub signer_protocol_configuration_reader_adapter: String,
    pub startup_protocol_configuration: ProtocolConfiguration,
    pub signed_entity_types: Vec<String>,
    pub aggregate_signature_types: Vec<AggregateSignatureType>,
    pub genesis_keys: GenesisKeys,
    pub use_relays: bool,
    pub chain_follower_aggregators: bool,
    pub chain_follower_aggregators_start_epoch_offset: u64,
    pub relay_signer_registration_mode: String,
    pub relay_signature_registration_mode: String,
    pub use_p2p_passive_relays: bool,
    pub skip_signature_delayer: bool,
    pub use_dmq: bool,
    pub dmq_node_flavor: Option<DmqNodeFlavor>,
    pub use_era_specific_work_dir: bool,
}

impl MithrilInfrastructureConfig {
    /// The aggregate signature type of the aggregator at the given index, a single configured
    /// type applying to every aggregator
    pub fn aggregate_signature_type_of(&self, aggregator_index: usize) -> AggregateSignatureType {
        match self.aggregate_signature_types.as_slice() {
            [single_type] => *single_type,
            types => types[aggregator_index],
        }
    }

    pub fn has_leader_follower_signer_registration(&self) -> bool {
        if &self.relay_signer_registration_mode == "passthrough" {
            self.number_of_aggregators > 1
        } else {
            false
        }
    }

    #[cfg(test)]
    pub fn dummy() -> Self {
        use mithril_common::test::double::Dummy;

        Self {
            number_of_aggregators: 1,
            number_of_signers: 1,
            server_port: 8080,
            devnet: Devnet::default(),
            ipfs_devnet: None,
            work_dir: PathBuf::from("/tmp/work"),
            store_dir: PathBuf::from("/tmp/store"),
            artifacts_dir: PathBuf::from("/tmp/artifacts"),
            bin_dir: PathBuf::from("/tmp/bin"),
            cardano_node_version: semver::Version::new(1, 0, 0),
            cardano_hard_fork_latest_era_at_epoch: 0,
            use_leios: false,
            mithril_run_interval: 10,
            mithril_era: "era1".to_string(),
            mithril_era_reader_adapter: "adapter1".to_string(),
            protocol_configuration_reader_adapter: "adapter1".to_string(),
            signer_protocol_configuration_reader_adapter: "adapter1".to_string(),
            startup_protocol_configuration: ProtocolConfiguration {
                epoch: Epoch(42),
                protocol_parameters: ProtocolParameters::new(10, 20, 0.123),
                cardano_transaction_signing_config: Some(CardanoTransactionsSigningConfig::dummy()),
                cardano_blocks_transactions_signing_config: Some(
                    CardanoBlocksTransactionsSigningConfig::dummy(),
                ),
                enabled_signed_entity_types: SignedEntityTypeDiscriminantsMessage::all_known(),
            },
            signed_entity_types: vec!["type1".to_string()],
            aggregate_signature_types: vec![AggregateSignatureType::Concatenation],
            genesis_keys: GenesisKeys::LEGACY,
            use_relays: false,
            chain_follower_aggregators: false,
            chain_follower_aggregators_start_epoch_offset: 2,
            relay_signer_registration_mode: "passthrough".to_string(),
            relay_signature_registration_mode: "passthrough".to_string(),
            use_p2p_passive_relays: false,
            skip_signature_delayer: false,
            use_dmq: false,
            dmq_node_flavor: Some(DmqNodeFlavor::Fake),
            use_era_specific_work_dir: false,
        }
    }
}

pub struct MithrilInfrastructure {
    toolkit: ScenarioToolkit,
    work_dir: PathBuf,
    artifacts_dir: PathBuf,
    bin_dir: PathBuf,
    devnet: Devnet,
    ipfs_devnet: Option<IpfsDevnet>,
    aggregators: Vec<Aggregator>,
    signers: Vec<Signer>,
    relay_aggregators: Vec<RelayAggregator>,
    relay_signers: Vec<RelaySigner>,
    relay_passives: Vec<RelayPassive>,
    cardano_node_version: semver::Version,
    cardano_hard_fork_latest_era_at_epoch: u16,
    use_leios: bool,
    cardano_chain_observer: Arc<dyn ChainObserver>,
    startup_protocol_configuration: ProtocolConfiguration,
    current_era: RwLock<String>,
    era_reader_adapter: String,
    signers_read_era_markers_sequence_number: bool,
    last_era_markers_sequence_number: Mutex<u64>,
    use_era_specific_work_dir: bool,
    aggregate_signature_types: Vec<AggregateSignatureType>,
    genesis_keys: GenesisKeys,
    chain_follower_aggregators: bool,
    chain_follower_aggregators_start_epoch_offset: u64,
    leader_start_epoch: Epoch,
}

impl MithrilInfrastructure {
    /// Sequence number of the era markers stored on chain at startup
    const STARTUP_ERA_MARKERS_SEQUENCE_NUMBER: u64 = 1;

    pub async fn start(
        toolkit: ScenarioToolkit,
        config: &MithrilInfrastructureConfig,
    ) -> StdResult<Self> {
        let chain_observer_type = "pallas";
        config.devnet.run().await?;
        if config.use_dmq && config.dmq_node_flavor == Some(DmqNodeFlavor::Haskell) {
            config.devnet.run_dmq().await?;
        }
        if let Some(ipfs_devnet) = &config.ipfs_devnet {
            ipfs_devnet.start().await?;
        }

        let devnet_topology = config.devnet.topology();
        let aggregator_cardano_nodes = &devnet_topology.full_nodes;
        let signer_cardano_nodes = &devnet_topology.pool_nodes;
        let signer_party_ids = signer_cardano_nodes
            .iter()
            .map(|s| s.party_id())
            .collect::<StdResult<Vec<PartyId>>>()?;
        let relay_signer_registration_mode = &config.relay_signer_registration_mode;
        let relay_signature_registration_mode = &config.relay_signature_registration_mode;

        let (leader_aggregator, follower_aggregators) = Self::prepare_aggregators(
            config,
            aggregator_cardano_nodes,
            config.ipfs_devnet.as_ref().map(|d| d.topology()),
            chain_observer_type,
        )
        .await?;

        if leader_aggregator.is_reading_protocol_configurations_on_chain() {
            Self::register_startup_protocol_configurations(
                &toolkit,
                &leader_aggregator,
                config,
                Vec::from([config.startup_protocol_configuration.clone()]),
            )
            .await?;
        }

        let signers_read_era_markers_sequence_number = Signer::can_read_sequenced_era_markers(
            &NodeVersion::fetch(Signer::BIN_NAME, &config.bin_dir)?,
        );
        Self::register_startup_era(
            &toolkit,
            &leader_aggregator,
            config,
            &EraMarkersDatumFormat::formats_to_store(
                Aggregator::can_read_sequenced_era_markers(leader_aggregator.version()),
                signers_read_era_markers_sequence_number,
                Self::STARTUP_ERA_MARKERS_SEQUENCE_NUMBER,
            ),
        )
        .await?;
        toolkit
            .wait
            .for_aggregator_at_target_epoch(
                &leader_aggregator,
                Epoch(1),
                "minimal epoch for the aggregator to handle startup discrepancies".to_string(),
            )
            .await?;
        leader_aggregator.serve().await?;
        let leader_start_epoch = leader_aggregator
            .chain_observer()
            .get_current_epoch()
            .await?
            .unwrap_or_default();

        let follower_aggregator_endpoints = follower_aggregators
            .iter()
            .map(|aggregator| aggregator.endpoint())
            .collect::<Vec<_>>();

        let (relay_aggregators, relay_signers, relay_passives) = Self::start_relays(
            config,
            leader_aggregator.endpoint(),
            &follower_aggregator_endpoints,
            &signer_party_ids,
            relay_signer_registration_mode.to_owned(),
            relay_signature_registration_mode.to_owned(),
        )?;

        let signers = Self::start_signers(
            config,
            leader_aggregator.endpoint(),
            signer_cardano_nodes,
            &relay_signers,
            leader_aggregator.is_reading_protocol_configurations_on_chain(),
        )
        .await?;

        let cardano_chain_observer = Arc::new(PallasChainObserver::new(
            &aggregator_cardano_nodes[0].socket_path,
            CardanoNetwork::TestNet(DEVNET_MAGIC_ID),
        ));

        let mut all_aggregators = vec![leader_aggregator];
        all_aggregators.extend(follower_aggregators);

        Ok(Self {
            toolkit,
            work_dir: config.work_dir.to_path_buf(),
            bin_dir: config.bin_dir.to_path_buf(),
            artifacts_dir: config.artifacts_dir.to_path_buf(),
            devnet: config.devnet.clone(),
            ipfs_devnet: config.ipfs_devnet.clone(),
            aggregators: all_aggregators,
            signers,
            relay_aggregators,
            relay_signers,
            relay_passives,
            cardano_chain_observer,
            cardano_node_version: config.cardano_node_version.clone(),
            cardano_hard_fork_latest_era_at_epoch: config.cardano_hard_fork_latest_era_at_epoch,
            use_leios: config.use_leios,
            startup_protocol_configuration: config.startup_protocol_configuration.clone(),
            current_era: RwLock::new(config.mithril_era.clone()),
            era_reader_adapter: config.mithril_era_reader_adapter.clone(),
            signers_read_era_markers_sequence_number,
            last_era_markers_sequence_number: Mutex::new(Self::STARTUP_ERA_MARKERS_SEQUENCE_NUMBER),
            use_era_specific_work_dir: config.use_era_specific_work_dir,
            aggregate_signature_types: config.aggregate_signature_types.clone(),
            genesis_keys: config.genesis_keys,
            chain_follower_aggregators: config.chain_follower_aggregators,
            chain_follower_aggregators_start_epoch_offset: config
                .chain_follower_aggregators_start_epoch_offset,
            leader_start_epoch,
        })
    }

    async fn register_startup_era(
        toolkit: &ScenarioToolkit,
        aggregator: &Aggregator,
        config: &MithrilInfrastructureConfig,
        datum_formats: &[EraMarkersDatumFormat],
    ) -> StdResult<()> {
        let era_epoch = Epoch(0);
        if config.mithril_era_reader_adapter == "cardano-chain" {
            toolkit
                .exec
                .register_era_marker(
                    aggregator,
                    &config.devnet,
                    &config.mithril_era,
                    era_epoch,
                    datum_formats,
                )
                .await?;
        }

        Ok(())
    }

    async fn register_startup_protocol_configurations(
        toolkit: &ScenarioToolkit,
        aggregator: &Aggregator,
        config: &MithrilInfrastructureConfig,
        protocol_configurations: Vec<ProtocolConfiguration>,
    ) -> StdResult<()> {
        if config.protocol_configuration_reader_adapter == "cardano-chain" {
            toolkit
                .exec
                .register_protocol_configurations(
                    aggregator,
                    &config.devnet,
                    protocol_configurations,
                )
                .await?;
        }

        Ok(())
    }

    pub async fn register_switch_to_next_era(&self, next_era: &str) -> StdResult<()> {
        let next_era_epoch = self
            .cardano_chain_observer
            .get_current_epoch()
            .await?
            .unwrap_or_default()
            + 1;
        if self.era_reader_adapter == "cardano-chain" {
            let devnet = self.devnet.clone();
            let mut last_era_markers_sequence_number =
                self.last_era_markers_sequence_number.lock().await;
            *last_era_markers_sequence_number += 1;
            let datum_formats = EraMarkersDatumFormat::formats_to_store(
                Aggregator::can_read_sequenced_era_markers(self.leader_aggregator().version()),
                self.signers_read_era_markers_sequence_number,
                *last_era_markers_sequence_number,
            );
            self.toolkit
                .exec
                .register_era_marker(
                    self.leader_aggregator(),
                    &devnet,
                    next_era,
                    next_era_epoch,
                    &datum_formats,
                )
                .await?;
        }
        let mut current_era = self.current_era.write().await;
        *current_era = next_era.to_owned();

        Ok(())
    }

    async fn prepare_aggregators(
        config: &MithrilInfrastructureConfig,
        full_nodes: &[FullNode],
        ipfs_devnet: Option<&[KuboNode]>,
        chain_observer_type: &str,
    ) -> StdResult<(Aggregator, Vec<Aggregator>)> {
        let [leader_node, follower_nodes @ ..] = full_nodes else {
            panic!("Can't prepare Aggregators: No full nodes found");
        };
        let leader_aggregator = Self::prepare_aggregator(
            0,
            leader_node,
            config,
            chain_observer_type,
            ipfs_devnet.and_then(|n| n.first()),
            None,
            None,
        )
        .await?;

        let mut follower_aggregators: Vec<Aggregator> = vec![];
        for (index, full_node) in follower_nodes.iter().enumerate() {
            let certificate_chain_aggregator_endpoint = config
                .chain_follower_aggregators
                .then(|| follower_aggregators.last().map(Aggregator::endpoint))
                .flatten();
            let aggregator = Self::prepare_aggregator(
                index + 1,
                full_node,
                config,
                chain_observer_type,
                ipfs_devnet.and_then(|n| n.get(index + 1)),
                Some(leader_aggregator.endpoint()),
                certificate_chain_aggregator_endpoint,
            )
            .await?;
            follower_aggregators.push(aggregator);
        }

        Ok((leader_aggregator, follower_aggregators))
    }

    async fn prepare_aggregator(
        index: usize,
        full_node: &FullNode,
        config: &MithrilInfrastructureConfig,
        chain_observer_type: &str,
        ipfs_kubo_node: Option<&KuboNode>,
        leader_aggregator_endpoint: Option<String>,
        certificate_chain_aggregator_endpoint: Option<String>,
    ) -> StdResult<Aggregator> {
        let aggregator_name = Aggregator::name_suffix(index);
        let is_leader = index == 0;

        if is_leader && let Some(kubo_node) = ipfs_kubo_node {
            kubo_node
                .create_ipns_keypair(IPNS_KEY_NAME_FOR_SNAPSHOT)
                .await
                .with_context(|| {
                    format!("Failed to create IPNS keypair for aggregator {aggregator_name}")
                })?;
        }

        let aggregator_artifacts_dir = config
            .artifacts_dir
            .join(format!("mithril-aggregator-{aggregator_name}"));
        let aggregator_store_dir = config.store_dir.join(format!("aggregator-{aggregator_name}"));
        let aggregator = Aggregator::new(&AggregatorConfig {
            index,
            name: &aggregator_name,
            server_port: config.server_port + index as u64,
            full_node,
            ipfs_kubo_node,
            cardano_cli_path: &config.devnet.cardano_cli_path(),
            work_dir: &config.work_dir,
            store_dir: &aggregator_store_dir,
            artifacts_dir: &aggregator_artifacts_dir,
            bin_dir: &config.bin_dir,
            cardano_node_version: &config.cardano_node_version,
            mithril_run_interval: config.mithril_run_interval,
            mithril_era: &config.mithril_era,
            mithril_era_reader_adapter: &config.mithril_era_reader_adapter,
            mithril_era_marker_address: &config.devnet.mithril_era_marker_address()?,
            protocol_configuration_reader_adapter: &config.protocol_configuration_reader_adapter,
            protocol_configuration_marker_address: &config
                .devnet
                .protocol_configuration_marker_address()?,
            startup_protocol_parameters: &config.startup_protocol_configuration.protocol_parameters,
            signed_entity_types: &config.signed_entity_types,
            aggregate_signature_type: config.aggregate_signature_type_of(index),
            chain_observer_type,
            leader_aggregator_endpoint: &leader_aggregator_endpoint,
            certificate_chain_aggregator_endpoint: &certificate_chain_aggregator_endpoint,
            genesis_keys: config.genesis_keys,
            use_dmq: config.use_dmq,
            dmq_node_flavor: &config.dmq_node_flavor,
        })?;

        if !aggregator.is_reading_protocol_configurations_on_chain() {
            aggregator
                .set_protocol_parameters(&config.startup_protocol_configuration.protocol_parameters)
                .await;
            aggregator
                .set_signing_config(
                    config
                        .startup_protocol_configuration
                        .cardano_transaction_signing_config
                        .clone(),
                    config
                        .startup_protocol_configuration
                        .cardano_blocks_transactions_signing_config
                        .clone(),
                )
                .await;
        }

        Ok(aggregator)
    }

    fn start_relays(
        config: &MithrilInfrastructureConfig,
        leader_aggregator_endpoint: String,
        follower_aggregator_endpoints: &[String],
        signers_party_ids: &[PartyId],
        relay_signer_registration_mode: String,
        relay_signature_registration_mode: String,
    ) -> StdResult<(Vec<RelayAggregator>, Vec<RelaySigner>, Vec<RelayPassive>)> {
        if !config.use_relays {
            return Ok((vec![], vec![], vec![]));
        }
        let aggregator_endpoints = [
            vec![leader_aggregator_endpoint.clone()],
            follower_aggregator_endpoints.to_vec(),
        ]
        .concat();

        let mut relay_aggregators: Vec<RelayAggregator> = vec![];
        let mut relay_signers: Vec<RelaySigner> = vec![];
        let mut relay_passives: Vec<RelayPassive> = vec![];

        info!("Starting the Mithril infrastructure in P2P mode (experimental)");

        let mut bootstrap_peer_addr = None;
        for (index, aggregator_endpoint) in aggregator_endpoints.iter().enumerate() {
            let mut relay_aggregator = RelayAggregator::new(
                index,
                config.server_port + index as u64 + 100,
                bootstrap_peer_addr.clone(),
                aggregator_endpoint,
                &config.work_dir,
                &config.bin_dir,
                config.use_dmq,
            )?;
            if bootstrap_peer_addr.is_none() {
                bootstrap_peer_addr = Some(relay_aggregator.peer_addr().to_owned());
            }
            relay_aggregator.start()?;
            relay_aggregators.push(relay_aggregator);
        }

        for (index, party_id) in signers_party_ids.iter().enumerate() {
            let mut relay_signer = RelaySigner::new(&RelaySignerConfiguration {
                signer_number: index + 1,
                listen_port: config.server_port + index as u64 + 200,
                server_port: config.server_port + index as u64 + 300,
                dial_to: bootstrap_peer_addr.clone(),
                relay_signer_registration_mode: relay_signer_registration_mode.clone(),
                relay_signature_registration_mode: relay_signature_registration_mode.clone(),
                aggregator_endpoint: &leader_aggregator_endpoint,
                party_id: party_id.clone(),
                work_dir: &config.work_dir,
                bin_dir: &config.bin_dir,
                use_dmq: config.use_dmq,
            })?;
            relay_signer.start()?;

            relay_signers.push(relay_signer);
        }

        if config.use_p2p_passive_relays {
            let mut relay_passive_id = 1;
            for (index, _aggregator_endpoint) in aggregator_endpoints.iter().enumerate() {
                let mut relay_passive_aggregator = RelayPassive::new(
                    config.server_port + index as u64 + 400,
                    bootstrap_peer_addr.clone(),
                    format!("{relay_passive_id}"),
                    &config.work_dir,
                    &config.bin_dir,
                )?;
                relay_passive_aggregator.start()?;
                relay_passives.push(relay_passive_aggregator);
                relay_passive_id += 1;
            }

            for (index, _party_id) in signers_party_ids.iter().enumerate() {
                let mut relay_passive_signer = RelayPassive::new(
                    config.server_port + index as u64 + 500,
                    bootstrap_peer_addr.clone(),
                    format!("{relay_passive_id}"),
                    &config.work_dir,
                    &config.bin_dir,
                )?;
                relay_passive_signer.start()?;
                relay_passives.push(relay_passive_signer);
                relay_passive_id += 1;
            }
        }

        Ok((relay_aggregators, relay_signers, relay_passives))
    }

    async fn start_signers(
        config: &MithrilInfrastructureConfig,
        leader_aggregator_endpoint: String,
        pool_nodes: &[PoolNode],
        relay_signers: &[RelaySigner],
        protocol_configurations_written_on_chain: bool,
    ) -> StdResult<Vec<Signer>> {
        let mut signers: Vec<Signer> = vec![];

        for (index, pool_node) in pool_nodes.iter().enumerate() {
            // 50% of signers with key certification if allow unverified signer registration
            // Or 100% of signers otherwise
            let enable_certification =
                index % 2 == 0 || cfg!(not(feature = "allow_skip_signer_certification"));
            let aggregator_endpoint = if config.use_relays {
                relay_signers[index].endpoint()
            } else {
                leader_aggregator_endpoint.clone()
            };

            let protocol_configuration_reader_adapter = if protocol_configurations_written_on_chain
            {
                &config.signer_protocol_configuration_reader_adapter
            } else {
                "http"
            };

            let signer = Signer::new(&SignerConfig {
                signer_number: index + 1,
                aggregator_endpoint,
                pool_node,
                cardano_cli_path: &config.devnet.cardano_cli_path(),
                work_dir: &config.work_dir,
                store_dir: &config.store_dir.join(format!("signer-{}", pool_node.party_id()?)),
                bin_dir: &config.bin_dir,
                mithril_run_interval: config.mithril_run_interval,
                mithril_era: &config.mithril_era,
                mithril_era_reader_adapter: &config.mithril_era_reader_adapter,
                mithril_era_marker_address: &config.devnet.mithril_era_marker_address()?,
                protocol_configuration_reader_adapter,
                protocol_configuration_marker_address: &config
                    .devnet
                    .protocol_configuration_marker_address()?,
                enable_certification,
                skip_signature_delayer: config.skip_signature_delayer,
                use_dmq: config.use_dmq,
                dmq_node_flavor: &config.dmq_node_flavor,
            })?;
            signer.start().await?;

            signers.push(signer);
        }

        Ok(signers)
    }

    pub async fn stop_nodes(&self) -> StdResult<()> {
        // Note: The aggregators should be stopped *last* since signers depend on it
        info!("Stopping Mithril infrastructure");
        for signer in &self.signers {
            signer.stop().await?;
        }

        for aggregator in self.aggregators() {
            aggregator.stop().await?;
        }

        Ok(())
    }

    pub fn can_certify_cardano_blocks_transactions(&self) -> bool {
        self.aggregators
            .iter()
            .all(|aggregator| aggregator.version().is_above_or_equal("0.8.25"))
            && self
                .signers
                .iter()
                .all(|signer| signer.version().is_above_or_equal("0.3.18"))
    }

    pub fn devnet(&self) -> &Devnet {
        &self.devnet
    }

    pub fn aggregators(&self) -> &[Aggregator] {
        &self.aggregators
    }

    pub fn aggregator(&self, index: usize) -> &Aggregator {
        &self.aggregators[index]
    }

    pub fn leader_aggregator(&self) -> &Aggregator {
        &self.aggregators[0]
    }

    pub fn follower_aggregators(&self) -> &[Aggregator] {
        &self.aggregators[1..]
    }

    pub fn follower_aggregator(&self, index: usize) -> &Aggregator {
        &self.aggregators[index + 1]
    }

    pub fn chains_follower_aggregators(&self) -> bool {
        self.chain_follower_aggregators
    }

    pub fn chain_follower_aggregators_start_epoch_offset(&self) -> u64 {
        self.chain_follower_aggregators_start_epoch_offset
    }

    pub fn leader_start_epoch(&self) -> Epoch {
        self.leader_start_epoch
    }

    pub fn signers(&self) -> &[Signer] {
        &self.signers
    }

    pub fn relay_aggregators(&self) -> &[RelayAggregator] {
        &self.relay_aggregators
    }

    pub fn relay_signers(&self) -> &[RelaySigner] {
        &self.relay_signers
    }

    pub fn relay_passives(&self) -> &[RelayPassive] {
        &self.relay_passives
    }

    pub fn client_ipfs_node(&self) -> Option<&KuboNode> {
        self.ipfs_devnet.as_ref().and_then(|d| d.topology().last())
    }

    pub fn chain_observer(&self) -> Arc<dyn ChainObserver> {
        self.cardano_chain_observer.clone()
    }

    pub fn startup_protocol_configuration(&self) -> &ProtocolConfiguration {
        &self.startup_protocol_configuration
    }

    pub fn cardano_node_version(&self) -> &semver::Version {
        &self.cardano_node_version
    }

    /// Whether the devnet starts in the Dijkstra era, so that its blocks must hold sub-transactions
    pub fn devnet_starts_in_dijkstra(&self) -> bool {
        Devnet::starts_in_dijkstra(
            &self.cardano_node_version,
            self.cardano_hard_fork_latest_era_at_epoch,
        )
    }

    pub fn use_leios(&self) -> bool {
        self.use_leios
    }

    pub fn most_constraining_aggregate_signature_type(&self) -> AggregateSignatureType {
        AggregateSignatureType::most_constraining(&self.aggregate_signature_types)
    }

    pub async fn build_client(&self, aggregator: &Aggregator) -> StdResult<Client> {
        let work_dir = {
            let mut artifacts_dir = self
                .artifacts_dir
                .join(format!("mithril-client-aggregator-{}", aggregator.name()));
            if self.use_era_specific_work_dir {
                let current_era = self.current_era.read().await;
                artifacts_dir = artifacts_dir.join(format!("era.{current_era}"));
            }
            if !artifacts_dir.exists() {
                fs::create_dir_all(&artifacts_dir)?;
            }

            artifacts_dir
        };

        Client::new(
            aggregator.endpoint(),
            &work_dir,
            &self.bin_dir,
            self.genesis_keys,
            &Aggregator::circuit_verification_key_registry_path(&self.work_dir),
        )
    }

    pub async fn tail_logs(&self, number_of_line: u64) -> StdResult<()> {
        for aggregator in self.aggregators() {
            aggregator.tail_logs(number_of_line).await?;
        }
        for signer in self.signers() {
            signer.tail_logs(number_of_line).await?;
        }
        for relay_aggregator in self.relay_aggregators() {
            relay_aggregator.tail_logs(number_of_line).await?;
        }
        for relay_signer in self.relay_signers() {
            relay_signer.tail_logs(number_of_line).await?;
        }
        for relay_passive in self.relay_passives() {
            relay_passive.tail_logs(number_of_line).await?;
        }

        Ok(())
    }

    pub async fn last_error_in_logs(&self, number_of_error: u64) -> StdResult<()> {
        for aggregator in self.aggregators() {
            aggregator.last_error_in_logs(number_of_error).await?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{AggregateSignatureType, MithrilInfrastructureConfig};

    #[test]
    fn a_single_aggregate_signature_type_applies_to_every_aggregator() {
        let config = MithrilInfrastructureConfig {
            aggregate_signature_types: vec![AggregateSignatureType::IvcSnark],
            ..MithrilInfrastructureConfig::dummy()
        };

        assert_eq!(
            AggregateSignatureType::IvcSnark,
            config.aggregate_signature_type_of(0)
        );
        assert_eq!(
            AggregateSignatureType::IvcSnark,
            config.aggregate_signature_type_of(2)
        );
    }

    #[test]
    fn several_aggregate_signature_types_apply_per_aggregator_index() {
        let config = MithrilInfrastructureConfig {
            aggregate_signature_types: vec![
                AggregateSignatureType::Concatenation,
                AggregateSignatureType::IvcSnark,
            ],
            ..MithrilInfrastructureConfig::dummy()
        };

        assert_eq!(
            AggregateSignatureType::Concatenation,
            config.aggregate_signature_type_of(0)
        );
        assert_eq!(
            AggregateSignatureType::IvcSnark,
            config.aggregate_signature_type_of(1)
        );
    }

    #[test]
    fn has_leader_follower_signer_registration_succeeds() {
        let config = MithrilInfrastructureConfig {
            relay_signer_registration_mode: "passthrough".to_string(),
            number_of_aggregators: 1,
            ..MithrilInfrastructureConfig::dummy()
        };

        assert!(!config.has_leader_follower_signer_registration());

        let config = MithrilInfrastructureConfig {
            relay_signer_registration_mode: "passthrough".to_string(),
            number_of_aggregators: 2,
            ..MithrilInfrastructureConfig::dummy()
        };

        assert!(config.has_leader_follower_signer_registration());

        let config = MithrilInfrastructureConfig {
            relay_signer_registration_mode: "p2p".to_string(),
            number_of_aggregators: 1,
            ..MithrilInfrastructureConfig::dummy()
        };

        assert!(!config.has_leader_follower_signer_registration());

        let config = MithrilInfrastructureConfig {
            relay_signer_registration_mode: "p2p".to_string(),
            number_of_aggregators: 2,
            ..MithrilInfrastructureConfig::dummy()
        };

        assert!(!config.has_leader_follower_signer_registration());
    }
}
