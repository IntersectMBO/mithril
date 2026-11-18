use anyhow::{Context, anyhow};
use clap::{Args, CommandFactory, Parser, Subcommand};
use slog::{Drain, Level, Logger};
use slog_scope::{error, info};
use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, File},
    path::{Path, PathBuf},
    process::{ExitCode, Termination},
    sync::Arc,
    time::Duration,
};
use thiserror::Error;
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::Mutex,
    task::JoinSet,
};

use mithril_common::{
    StdResult,
    entities::{
        BlockNumber, BlockNumberOffset, CardanoBlocksTransactionsSigningConfig,
        CardanoTransactionsSigningConfig, Epoch, ProtocolParameters, SignedEntityTypeDiscriminants,
    },
    messages::SignedEntityTypeDiscriminantsMessage,
};
use mithril_doc::GenerateDocCommands;
use mithril_end_to_end::scenario::{FullScenario, MinimalScenario, RunOnlyScenario};
use mithril_end_to_end::toolkit::{ScenarioToolkit, ScenarioToolkitContext};
use mithril_end_to_end::{
    AggregateSignatureType, Aggregator, Client, CompatibilityChecker, CompatibilityCheckerError,
    Devnet, DevnetBootstrapArgs, DmqNodeFlavor, GenesisKeys, IpfsDevnet, IpfsDevnetBootstrapArgs,
    IpfsDevnetMode, LeiosDevnetArgs, MithrilInfrastructure, MithrilInfrastructureConfig,
    NodeVersion, ProtocolConfiguration, RelaySigner, RetryableDevnetError, Signer,
};

/// Default signed entity types used by scenarios that support multiple entities, such as Full and RunOnly.
const DEFAULT_SIGNED_ENTITY_TYPES: &str =
    "CardanoTransactions,CardanoBlocksTransactions,CardanoStakeDistribution,CardanoDatabase";

/// Tests args
#[derive(Parser, Debug, Clone)]
pub struct Cli {
    /// Test scenario to run
    #[command(subcommand)]
    scenario: Option<ScenarioArgs>,

    /// A directory where all logs, generated devnet artifacts, snapshots and store folder
    /// will be located.
    ///
    /// Optional: if not set it will default to `{system_temp_folder}/mithril-end-to-end`
    /// Exception for MacOS: default is `./mithril-end-to-end` as the length of the temporary directory's path
    /// is too long. It causes the maximum path size of the node.sock file to be exceeded.
    #[clap(long)]
    work_directory: Option<PathBuf>,

    /// Directory to the mithril binaries
    ///
    /// It must contains the binaries of the aggregator, signer and client.
    ///
    /// Defaults to current folder
    #[clap(long, default_value = ".")]
    bin_directory: PathBuf,

    #[command(flatten)]
    cardano_devnet: CardanoDevnetArgs,

    #[command(flatten)]
    mithril: MithrilArgs,

    #[command(flatten)]
    network_topology: NetworkTopologyArgs,

    /// Verbosity level
    #[clap(
        short,
        long,
        action = clap::ArgAction::Count,
        help = "Verbosity level, add more v to increase"
    )]
    verbose: u8,
}

#[derive(Subcommand, Debug, Clone, PartialEq)]
enum ScenarioArgs {
    /// Run the full scenario (bootstrap, run, shutdown) [default]
    Full {
        /// Will check the ledger snapshot conversion step using utxo-hd snapshot-converter
        #[clap(long)]
        check_client_cli_snapshot_converter: bool,

        /// Signed entity types parameters (discriminants names in an ordered comma separated list).
        #[clap(
            long,
            value_delimiter = ',',
            default_value = DEFAULT_SIGNED_ENTITY_TYPES
        )]
        signed_entity_types: Vec<String>,
    },
    Minimal {
        /// Additional signed entity type to enable.
        #[clap(long, default_value_t = SignedEntityTypeDiscriminants::CardanoDatabase)]
        signed_entity_type: SignedEntityTypeDiscriminants,
    },
    /// Bootstrap a Cardano devnet, Mithril Aggregators and Signers, and run continuously
    RunOnly {
        /// Signed entity types parameters (discriminants names in an ordered comma separated list).
        #[clap(
            long,
            value_delimiter = ',',
            default_value = DEFAULT_SIGNED_ENTITY_TYPES
        )]
        signed_entity_types: Vec<String>,
    },
    // Note: not a scenario, but clap doesn't support more than one subcommand per command
    #[clap(alias("doc"), hide(true))]
    GenerateDoc(GenerateDocCommands),
}

impl Default for ScenarioArgs {
    fn default() -> Self {
        Self::Full {
            check_client_cli_snapshot_converter: false,
            signed_entity_types: DEFAULT_SIGNED_ENTITY_TYPES.split(',').map(String::from).collect(),
        }
    }
}

impl ScenarioArgs {
    fn signed_entity_types(&self) -> Vec<String> {
        match self {
            ScenarioArgs::Full {
                signed_entity_types,
                ..
            } => signed_entity_types.clone(),
            ScenarioArgs::Minimal { signed_entity_type } => vec![signed_entity_type.to_string()],
            ScenarioArgs::RunOnly {
                signed_entity_types,
                ..
            } => signed_entity_types.clone(),
            ScenarioArgs::GenerateDoc(..) => vec![],
        }
    }
}

#[derive(Args, Debug, Clone)]
struct NetworkTopologyArgs {
    /// Number of aggregators
    #[clap(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..))]
    number_of_aggregators: u8,

    /// Number of signers
    #[clap(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(1..))]
    number_of_signers: u8,

    /// Use Mithril relays
    #[clap(long)]
    use_relays: bool,

    /// Chain the follower aggregators: each follower synchronizes its certificate chain from the
    /// previous follower instead of the leader aggregator (the first follower keeps the leader)
    #[clap(long)]
    chain_follower_aggregators: bool,

    /// Number of epochs a chained follower aggregator starts after the epoch at which the
    /// aggregator it follows started (used only when 'chain_follower_aggregators' is set)
    #[clap(long, default_value_t = 2)]
    chain_follower_aggregators_start_epoch_offset: u64,

    /// Signer registration relay mode (used only when 'use_relays' is set, can be 'passthrough' or 'p2p')
    #[clap(long, default_value = "passthrough")]
    relay_signer_registration_mode: String,

    /// Signature registration relay mode (used only when 'use_relays' is set, can be 'passthrough' or 'p2p')
    #[clap(long, default_value = "p2p")]
    relay_signature_registration_mode: String,

    /// Enable P2P passive relays in P2P mode (used only when 'use_relays' is set)
    #[clap(long, default_value = "false")]
    use_p2p_passive_relays: bool,

    /// Use DMQ protocol (used to broadcast signatures)
    #[clap(long)]
    use_dmq: bool,

    /// DMQ node flavor (used only when 'use_dmq' is set, can be 'haskell' or 'fake')
    ///
    /// 'haskell': will use the DMQ network created within the 'cardano-devnet'
    /// 'fake': will use a fake DMQ network within created with the Mithril relay
    #[arg(long, value_enum, default_value = "haskell")]
    dmq_node_flavor: Option<DmqNodeFlavor>,

    /// Haskell DMQ node version
    #[clap(long)]
    dmq_node_version: Option<String>,

    /// Enable upload and download to an IPFS devnet
    #[clap(long)]
    use_ipfs: bool,

    /// Path to an existing IPFS devnet swarm to attach to.
    ///
    /// The target devnet must have at least one node per aggregator plus one for the client.
    ///
    /// If set, the target devnet will be attached to, started if needed, and left running after the test.
    /// If unset, a new IPFS devnet will be created in the end-to-end working directory.
    #[clap(long, requires = "use_ipfs")]
    ipfs_devnet_to_attach: Option<PathBuf>,

    /// Directory containing scripts to bootstrap an IPFS devnet
    #[clap(long, default_value = "./ipfs_devnet")]
    ipfs_devnet_scripts_directory: PathBuf,
}

#[derive(Args, Debug, Clone)]
struct MithrilArgs {
    /// Mithril run interval for nodes (in ms)
    #[clap(long, default_value_t = 125)]
    mithril_run_interval: u32,

    /// Mithril era to run
    #[clap(long, default_value = "pythagoras")]
    mithril_era: String,

    /// Mithril next era to run
    #[clap(long)]
    mithril_next_era: Option<String>,

    /// Mithril re-genesis on era switch (used only when 'mithril_next_era' is set)
    #[clap(long, default_value_t = false)]
    mithril_era_regenesis_on_switch: bool,

    /// Mithril era reader adapter
    #[clap(long, default_value = "cardano-chain")]
    mithril_era_reader_adapter: String,

    /// Protocol configuration reader adapter
    #[clap(long, default_value = "cardano-chain")]
    protocol_configuration_reader_adapter: String,

    /// Protocol configuration reader adapter used by signers
    #[clap(long, default_value = "cardano-chain")]
    signer_protocol_configuration_reader_adapter: String,

    /// Aggregate signature types used to create the certificates: a single one for every
    /// aggregator, or one per aggregator in their order (leader first), comma separated
    #[clap(
        long = "aggregate-signature-type",
        value_enum,
        value_delimiter = ',',
        default_value = "Concatenation"
    )]
    aggregate_signature_types: Vec<AggregateSignatureType>,

    /// Skip the signature delayer in mithril-signer
    #[clap(long)]
    skip_signature_delayer: bool,
}

#[derive(Args, Debug, Clone)]
struct CardanoDevnetArgs {
    /// Directory containing scripts to bootstrap a devnet
    #[clap(long, default_value = "./devnet")]
    devnet_scripts_directory: PathBuf,

    /// Length of a Cardano slot in the devnet (in s, 0.10 by default and in Leios mode)
    #[clap(long)]
    cardano_slot_length: Option<f64>,

    /// Length of a Cardano epoch in the devnet (multiple of the slot length, 30 by default and 300 in Leios mode)
    #[clap(long)]
    cardano_epoch_length: Option<f64>,

    /// Active slots coefficient of the devnet (1.0 by default and 0.1 in Leios mode)
    #[clap(long)]
    cardano_active_slots_coeff: Option<f64>,

    /// Cardano node version, must be a valid semver version
    #[clap(long, default_value = "11.1.3")]
    cardano_node_version: semver::Version,

    /// Epoch of the hard fork from Conway to Dijkstra, requires cardano-node 11.2.0 or later
    #[clap(long, default_value_t = 0)]
    cardano_hard_fork_latest_era_at_epoch: u16,

    /// Skip cardano binaries download
    /// (will use the ones in the `bin` folder of the `Args::devnet_scripts_directory`, which defaults to `./devnet/bin`)
    #[clap(long)]
    skip_cardano_bin_download: bool,

    /// URL to download cardano binaries from (if not set, it will default to the official cardano releases)
    #[clap(long)]
    cardano_binary_url: Option<String>,

    /// Settings of the Leios mode of the devnet
    #[clap(flatten)]
    leios: LeiosCliArgs,
}

/// Settings of the Leios mode of the devnet
#[derive(Args, Debug, Clone)]
struct LeiosCliArgs {
    /// Run the devnet in Leios mode (requires a Cardano node supporting Leios, cardano-node 11.2.0 or later
    /// and a hard fork at epoch 0): the pools vote on endorser blocks, a transaction load gets them certified, and the Cardano database
    /// check verifies that the client restored the closure of every certified endorser block
    #[clap(long)]
    use_leios: bool,

    /// Duration of the transaction load of the Leios mode (in s, the default of the devnet scripts if not set)
    #[clap(long)]
    leios_load_duration: Option<u32>,

    /// Rate of the transaction load of the Leios mode (in transactions per second)
    #[clap(long, default_value_t = 30)]
    leios_load_tps: u32,

    /// Length of the Leios announcement period (in ms, the default of the devnet scripts if not set)
    #[clap(long)]
    leios_announcement_period_ms: Option<u32>,

    /// Length of the Leios vote period (in ms, the default of the devnet scripts if not set)
    #[clap(long)]
    leios_vote_period_ms: Option<u32>,

    /// Length of the Leios diffusion period (in ms, the default of the devnet scripts if not set)
    #[clap(long)]
    leios_diffusion_period_ms: Option<u32>,
}

impl LeiosCliArgs {
    /// Settings given to the devnet, none when the Leios mode is off
    fn devnet_args(&self) -> Option<LeiosDevnetArgs> {
        self.use_leios.then_some(LeiosDevnetArgs {
            leios_load_duration: self.leios_load_duration,
            leios_load_tps: self.leios_load_tps,
            leios_announcement_period_ms: self.leios_announcement_period_ms,
            leios_vote_period_ms: self.leios_vote_period_ms,
            leios_diffusion_period_ms: self.leios_diffusion_period_ms,
        })
    }
}

impl CardanoDevnetArgs {
    fn cardano_slot_length(&self) -> f64 {
        self.cardano_slot_length.unwrap_or(0.10)
    }

    fn cardano_epoch_length(&self) -> f64 {
        self.cardano_epoch_length
            .unwrap_or(if self.leios.use_leios { 300.0 } else { 30.0 })
    }

    fn cardano_active_slots_coeff(&self) -> f64 {
        self.cardano_active_slots_coeff
            .unwrap_or(if self.leios.use_leios { 0.1 } else { 1.0 })
    }

    fn validate(&self) -> StdResult<()> {
        if self.leios.use_leios
            && (!Devnet::runs_dijkstra(&self.cardano_node_version)
                || self.cardano_hard_fork_latest_era_at_epoch != 0)
        {
            return Err(anyhow!(
                "The 'use_leios' parameter requires cardano-node {} or later with the hard fork to the latest era at epoch 0",
                Devnet::MIN_CARDANO_NODE_VERSION_WITH_DIJKSTRA
            ));
        }

        if self.cardano_hard_fork_latest_era_at_epoch != 0
            && !Devnet::runs_dijkstra(&self.cardano_node_version)
        {
            return Err(anyhow!(
                "The 'cardano_hard_fork_latest_era_at_epoch' parameter requires cardano-node {} or later: the devnet forks to every era up to Conway at epoch 0 and only forks to Dijkstra later",
                Devnet::MIN_CARDANO_NODE_VERSION_WITH_DIJKSTRA
            ));
        }

        Ok(())
    }
}

impl Cli {
    fn log_level(&self) -> Level {
        match self.verbose {
            0 => Level::Error,
            1 => Level::Warning,
            2 => Level::Info,
            3 => Level::Debug,
            _ => Level::Trace,
        }
    }

    fn validate(&self) -> StdResult<()> {
        self.cardano_devnet.validate()?;

        if !self.network_topology.use_relays && self.network_topology.number_of_aggregators >= 2 {
            return Err(anyhow!(
                "The 'use_relays' parameter must be activated to run more than one aggregator"
            ));
        }

        let number_of_aggregate_signature_types = self.mithril.aggregate_signature_types.len();
        if number_of_aggregate_signature_types != 1
            && number_of_aggregate_signature_types
                != self.network_topology.number_of_aggregators as usize
        {
            return Err(anyhow!(
                "The 'aggregate_signature_type' parameter must hold a single value or one value per aggregator"
            ));
        }

        Ok(())
    }
}

fn main() -> AppResult {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async { main_exec().await })
        .into()
}

async fn main_exec() -> StdResult<()> {
    let args = Cli::parse();

    if let Some(ScenarioArgs::GenerateDoc(cmd)) = &args.scenario {
        return cmd.execute(&mut Cli::command()).map_err(|message| anyhow!(message));
    }

    let work_dir = {
        let dir = match &args.work_directory {
            Some(path) => path.to_owned(),
            None => {
                if cfg!(target_os = "macos") {
                    PathBuf::from("./mithril_end_to_end")
                } else {
                    std::env::temp_dir().join("mithril_end_to_end")
                }
            }
        };
        create_workdir_if_not_exist_clean_otherwise(&dir)?;
        std::path::absolute(&dir).with_context(|| {
            format!(
                "Failed to resolve absolute work directory path: {}",
                dir.display()
            )
        })?
    };

    let _guard = slog_scope::set_global_logger(build_logger(
        &args,
        &work_dir.join("mithril-end-to-end.log"),
    ));

    info!("Starting Mithril End-to-End test suite"; "args" => #?args);

    let artifacts_dir = {
        let path = work_dir.join("artifacts");
        fs::create_dir(&path).with_context(|| "Artifacts dir creation failure")?;
        path
    };
    let store_dir = {
        let path = work_dir.join("stores");
        fs::create_dir(&path).with_context(|| "Stores dir creation failure")?;
        path
    };

    let mut app = App::new();
    let mut app_stopper = AppStopper::new(&app);
    let mut join_set = JoinSet::new();
    with_graceful_shutdown(&mut join_set);

    join_set.spawn(async move { app.run(args, work_dir, store_dir, artifacts_dir).await });

    let res = match join_set.join_next().await {
        Some(Ok(tasks_result)) => tasks_result,
        Some(Err(join_set_error)) => Err(anyhow!(join_set_error)).with_context(|| "JoinSet error"),
        None => Ok(()),
    };

    app_stopper.stop().await;
    join_set.shutdown().await;

    res
}

#[derive(Debug)]
enum AppResult {
    Success(),
    UnretryableError(anyhow::Error),
    RetryableError(anyhow::Error),
    Cancelled(anyhow::Error),
    IncompatibleNode(anyhow::Error),
}

impl AppResult {
    fn exit_code(&self) -> ExitCode {
        match self {
            AppResult::Success() => ExitCode::SUCCESS,
            AppResult::UnretryableError(..) | AppResult::Cancelled(..) => ExitCode::FAILURE,
            AppResult::RetryableError(..) => ExitCode::from(2),
            AppResult::IncompatibleNode(..) => ExitCode::from(3),
        }
    }
}

impl fmt::Display for AppResult {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            AppResult::Success() => write!(f, "Success"),
            AppResult::UnretryableError(error) => write!(f, "Error(Unretryable): {error:?}"),
            AppResult::RetryableError(error) => write!(f, "Error(Retryable): {error:?}"),
            AppResult::Cancelled(error) => write!(f, "Cancelled: {error:?}"),
            AppResult::IncompatibleNode(error) => write!(f, "{error:?}"),
        }
    }
}

impl Termination for AppResult {
    fn report(self) -> ExitCode {
        let exit_code = self.exit_code();
        println!(" ");
        println!("{:-^100}", "");
        println!("Mithril End to End test outcome:");
        println!("{:-^100}", "");
        println!("{self}");

        exit_code
    }
}

impl From<StdResult<()>> for AppResult {
    fn from(result: StdResult<()>) -> Self {
        match result {
            Ok(()) => AppResult::Success(),
            Err(error) => {
                if error.is::<RetryableDevnetError>() {
                    AppResult::RetryableError(error)
                } else if error.is::<SignalError>() {
                    AppResult::Cancelled(error)
                } else if error.is::<CompatibilityCheckerError>() {
                    AppResult::IncompatibleNode(error)
                } else {
                    AppResult::UnretryableError(error)
                }
            }
        }
    }
}

struct App {
    devnet: Arc<Mutex<Option<Devnet>>>,
    ipfs_devnet: Arc<Mutex<Option<IpfsDevnet>>>,
    infrastructure: Arc<Mutex<Option<Arc<MithrilInfrastructure>>>>,
}

impl App {
    fn new() -> Self {
        Self {
            devnet: Arc::new(Mutex::new(None)),
            ipfs_devnet: Arc::new(Mutex::new(None)),
            infrastructure: Arc::new(Mutex::new(None)),
        }
    }

    async fn tail_logs(&self) {
        if let Some(infrastructure) = self.infrastructure.lock().await.as_ref() {
            let _ = infrastructure.tail_logs(40).await.inspect_err(|e| {
                error!("Failed to tail logs: {}", e);
            });
        }
    }

    async fn last_error_in_logs(&self) {
        if let Some(infrastructure) = self.infrastructure.lock().await.as_ref() {
            let _ = infrastructure.last_error_in_logs(1).await.inspect_err(|e| {
                error!("Failed to grep error in logs: {}", e);
            });
        }
    }

    pub async fn run(
        &mut self,
        args: Cli,
        work_dir: PathBuf,
        store_dir: PathBuf,
        artifacts_dir: PathBuf,
    ) -> StdResult<()> {
        let server_port = 8080;
        args.validate()?;
        let scenario = args.scenario.unwrap_or_default();
        let use_relays = args.network_topology.use_relays;
        let relay_signer_registration_mode = args.network_topology.relay_signer_registration_mode;
        let relay_signature_registration_mode =
            args.network_topology.relay_signature_registration_mode;
        let use_dmq = args.network_topology.use_dmq;

        let use_p2p_passive_relays = args.network_topology.use_p2p_passive_relays;

        let aggregator_version =
            NodeVersion::fetch_semver(Aggregator::BIN_NAME, &args.bin_directory)?;
        let client_version = NodeVersion::fetch_semver(Client::BIN_NAME, &args.bin_directory)?;
        CompatibilityChecker::default().check(BTreeMap::from([
            (Aggregator::BIN_NAME, aggregator_version.clone()),
            (
                Signer::BIN_NAME,
                NodeVersion::fetch_semver(Signer::BIN_NAME, &args.bin_directory)?,
            ),
            (Client::BIN_NAME, client_version.clone()),
            (
                RelaySigner::BIN_NAME,
                NodeVersion::fetch_semver(RelaySigner::BIN_NAME, &args.bin_directory)?,
            ),
            (
                "cardano-node",
                args.cardano_devnet.cardano_node_version.to_owned(),
            ),
        ]))?;
        let genesis_keys = GenesisKeys::select(
            &args.mithril.mithril_era,
            args.mithril.mithril_next_era.as_deref(),
            &NodeVersion::new(aggregator_version),
            &NodeVersion::new(client_version),
        );

        let toolkit = ScenarioToolkit::new(ScenarioToolkitContext::new_from_cardano_epoch(
            args.cardano_devnet.cardano_slot_length(),
            args.cardano_devnet.cardano_epoch_length(),
        ));

        let aggregate_signature_type =
            AggregateSignatureType::most_constraining(&args.mithril.aggregate_signature_types);
        let startup_protocol_configuration =
            Self::build_startup_protocol_configuration(&aggregate_signature_type);
        if aggregate_signature_type.uses_circuit_verification_keys() {
            info!(
                "Bootstrapping the circuit verification key registry";
                "aggregate_signature_type" => %aggregate_signature_type
            );
            Aggregator::bootstrap_circuit_key_registry(
                &work_dir,
                &args.bin_directory,
                genesis_keys,
                &startup_protocol_configuration.protocol_parameters,
                aggregate_signature_type,
            )
            .await?;
        }

        // Bootstrapped before the Cardano devnet, whose genesis start time is computed at bootstrap:
        // a slow Kubo download in between would start the Cardano nodes past it.
        let ipfs_devnet = if args.network_topology.use_ipfs {
            let (mode, swarm_target_dir) =
                if let Some(swarm_dir) = args.network_topology.ipfs_devnet_to_attach {
                    (IpfsDevnetMode::Detached, swarm_dir)
                } else {
                    (IpfsDevnetMode::Spawn, work_dir.join("ipfs_devnet"))
                };

            let devnet = IpfsDevnet::bootstrap(&IpfsDevnetBootstrapArgs {
                devnet_scripts_dir: args.network_topology.ipfs_devnet_scripts_directory,
                // One per aggregator + one for the Mithril Client
                number_of_nodes: args.network_topology.number_of_aggregators + 1,
                swarm_target_dir,
                kubo_version: None,
                mode,
                // All the nodes: the aggregators authenticate with Basic credentials and the
                // Mithril Client with a Bearer token
                rpc_authenticated_nodes: args.network_topology.number_of_aggregators + 1,
            })
            .await?;
            Some(devnet)
        } else {
            None
        };
        *self.ipfs_devnet.lock().await = ipfs_devnet.clone();

        let cardano_slot_length = args.cardano_devnet.cardano_slot_length();
        let cardano_epoch_length = args.cardano_devnet.cardano_epoch_length();
        let cardano_active_slots_coeff = args.cardano_devnet.cardano_active_slots_coeff();
        let devnet = Devnet::bootstrap(&DevnetBootstrapArgs {
            devnet_scripts_dir: args.cardano_devnet.devnet_scripts_directory,
            artifacts_target_dir: work_dir.join("devnet"),
            number_of_pool_nodes: args.network_topology.number_of_signers,
            number_of_full_nodes: args.network_topology.number_of_aggregators,
            cardano_slot_length,
            cardano_epoch_length,
            cardano_active_slots_coeff,
            cardano_node_version: args.cardano_devnet.cardano_node_version.to_owned(),
            dmq_node_version: args.network_topology.dmq_node_version.clone(),
            cardano_hard_fork_latest_era_at_epoch: args
                .cardano_devnet
                .cardano_hard_fork_latest_era_at_epoch,
            skip_cardano_bin_download: args.cardano_devnet.skip_cardano_bin_download,
            cardano_binary_url: args.cardano_devnet.cardano_binary_url.clone(),
            leios: args.cardano_devnet.leios.devnet_args(),
        })
        .await?;
        *self.devnet.lock().await = Some(devnet.clone());

        let infrastructure = Arc::new(
            MithrilInfrastructure::start(
                toolkit.clone(),
                &MithrilInfrastructureConfig {
                    number_of_aggregators: args.network_topology.number_of_aggregators,
                    number_of_signers: args.network_topology.number_of_signers,
                    server_port,
                    devnet: devnet.clone(),
                    ipfs_devnet: ipfs_devnet.clone(),
                    work_dir,
                    store_dir,
                    artifacts_dir,
                    bin_dir: args.bin_directory,
                    cardano_node_version: args.cardano_devnet.cardano_node_version,
                    cardano_hard_fork_latest_era_at_epoch: args
                        .cardano_devnet
                        .cardano_hard_fork_latest_era_at_epoch,
                    use_leios: args.cardano_devnet.leios.use_leios,
                    mithril_run_interval: args.mithril.mithril_run_interval,
                    mithril_era: args.mithril.mithril_era,
                    mithril_era_reader_adapter: args.mithril.mithril_era_reader_adapter,
                    protocol_configuration_reader_adapter: args
                        .mithril
                        .protocol_configuration_reader_adapter,
                    signer_protocol_configuration_reader_adapter: args
                        .mithril
                        .signer_protocol_configuration_reader_adapter,
                    startup_protocol_configuration,
                    signed_entity_types: scenario.signed_entity_types(),
                    aggregate_signature_types: args.mithril.aggregate_signature_types,
                    genesis_keys,
                    use_dmq,
                    dmq_node_flavor: args.network_topology.dmq_node_flavor,
                    use_relays,
                    chain_follower_aggregators: args.network_topology.chain_follower_aggregators,
                    chain_follower_aggregators_start_epoch_offset: args
                        .network_topology
                        .chain_follower_aggregators_start_epoch_offset,
                    relay_signer_registration_mode,
                    relay_signature_registration_mode,
                    skip_signature_delayer: args.mithril.skip_signature_delayer,
                    use_p2p_passive_relays,
                    use_era_specific_work_dir: args.mithril.mithril_next_era.is_some(),
                },
            )
            .await?,
        );
        *self.infrastructure.lock().await = Some(infrastructure.clone());

        let (runner, run_forever): (StdResult<()>, bool) = match scenario {
            ScenarioArgs::Full {
                check_client_cli_snapshot_converter,
                signed_entity_types,
            } => {
                let runner = FullScenario::new(
                    toolkit,
                    infrastructure,
                    signed_entity_types,
                    check_client_cli_snapshot_converter,
                    args.mithril.mithril_next_era,
                    args.mithril.mithril_era_regenesis_on_switch,
                )
                .run()
                .await;
                (runner, false)
            }
            ScenarioArgs::Minimal { signed_entity_type } => (
                MinimalScenario::new(toolkit, infrastructure, signed_entity_type)
                    .run()
                    .await,
                false,
            ),
            ScenarioArgs::RunOnly { .. } => (
                RunOnlyScenario::new(toolkit, infrastructure).run().await,
                true,
            ),
            ScenarioArgs::GenerateDoc(_) => {
                unreachable!("ScenarioArgs::GenerateDoc should not be used here")
            }
        };

        match runner.with_context(|| "Mithril End to End test failed") {
            Ok(()) if run_forever => loop {
                info!(
                    "Mithril end to end is running and will remain active until manually stopped..."
                );
                tokio::time::sleep(Duration::from_secs(5)).await;
            },
            Ok(()) => Ok(()),
            Err(error) => {
                self.tail_logs().await;
                self.last_error_in_logs().await;
                Err(error)
            }
        }
    }

    fn build_startup_protocol_configuration(
        aggregate_signature_type: &AggregateSignatureType,
    ) -> ProtocolConfiguration {
        let protocol_parameters = match aggregate_signature_type {
            AggregateSignatureType::Concatenation => ProtocolParameters {
                k: 274,
                m: 420,
                phi_f: 0.77,
            },
            AggregateSignatureType::Snark | AggregateSignatureType::IvcSnark => {
                ProtocolParameters {
                    k: 5,
                    m: 9,
                    phi_f: 0.95,
                }
            }
        };
        ProtocolConfiguration {
            epoch: Epoch(0),
            protocol_parameters,
            cardano_transaction_signing_config: Some(CardanoTransactionsSigningConfig {
                security_parameter: BlockNumberOffset(1),
                step: BlockNumber(15),
            }),
            cardano_blocks_transactions_signing_config: Some(
                CardanoBlocksTransactionsSigningConfig {
                    security_parameter: BlockNumberOffset(1),
                    step: BlockNumber(15),
                },
            ),
            enabled_signed_entity_types: SignedEntityTypeDiscriminantsMessage::all_known(),
        }
    }
}

struct AppStopper {
    devnet: Arc<Mutex<Option<Devnet>>>,
    ipfs_devnet: Arc<Mutex<Option<IpfsDevnet>>>,
    infrastructure: Arc<Mutex<Option<Arc<MithrilInfrastructure>>>>,
}

impl AppStopper {
    pub fn new(app: &App) -> Self {
        Self {
            devnet: app.devnet.clone(),
            ipfs_devnet: app.ipfs_devnet.clone(),
            infrastructure: app.infrastructure.clone(),
        }
    }

    pub async fn stop(&mut self) {
        if let Some(infrastructure) = self.infrastructure.lock().await.as_mut() {
            let _ = infrastructure.stop_nodes().await.inspect_err(|e| {
                error!("Failed to stop nodes: {}", e);
            });
        }
        if let Some(devnet) = self.devnet.lock().await.as_ref() {
            let _ = devnet.stop().await.inspect_err(|e| {
                error!("Failed to stop Cardano devnet: {}", e);
            });
        }
        if let Some(ipfs_devnet) = self.ipfs_devnet.lock().await.as_ref() {
            let _ = ipfs_devnet.stop().await.inspect_err(|e| {
                error!("Failed to stop IPFS devnet: {}", e);
            });
        }
    }
}

fn build_logger(args: &Cli, log_file: &Path) -> Logger {
    let terminal_drain = {
        let decorator = slog_term::TermDecorator::new().build();
        let drain = slog_term::FullFormat::new(decorator).build().fuse();
        let drain = slog::LevelFilter::new(drain, args.log_level()).fuse();
        slog_async::Async::new(drain).build().fuse()
    };

    let file_drain = {
        let file = File::create(log_file).expect("failed to open log file at {log_file}");
        let decorator = slog_term::PlainSyncDecorator::new(file);
        let drain = slog_term::FullFormat::new(decorator).build().fuse();
        let drain = slog::LevelFilter::new(drain, args.log_level()).fuse();
        slog_async::Async::new(drain).build().fuse()
    };

    let slog_duplicate = slog::Duplicate::new(terminal_drain, file_drain).fuse();

    Logger::root(slog_duplicate, slog::o!())
}

fn create_workdir_if_not_exist_clean_otherwise(work_dir: &Path) -> StdResult<()> {
    if work_dir.exists() {
        fs::remove_dir_all(work_dir).with_context(|| {
            format!("Previous work dir removal failed '{}'", work_dir.display())
        })?;
    }
    fs::create_dir_all(work_dir)
        .with_context(|| format!("Work dir creation failure '{}'", work_dir.display()))
}

#[derive(Error, Debug, PartialEq, Eq)]
#[error("Signal received: `{0}`")]
pub struct SignalError(pub String);

fn with_graceful_shutdown(join_set: &mut JoinSet<StdResult<()>>) {
    join_set.spawn(async move {
        let mut sigterm = signal(SignalKind::terminate()).expect("Failed to create SIGTERM signal");
        sigterm.recv().await;

        Err(anyhow!(SignalError("SIGTERM".to_string())))
    });

    join_set.spawn(async move {
        let mut sigterm = signal(SignalKind::interrupt()).expect("Failed to create SIGINT signal");
        sigterm.recv().await;

        Err(anyhow!(SignalError("SIGINT".to_string())))
    });

    join_set.spawn(async move {
        let mut sigterm = signal(SignalKind::quit()).expect("Failed to create SIGQUIT signal");
        sigterm.recv().await;

        Err(anyhow!(SignalError("SIGQUIT".to_string())))
    });
}

#[cfg(test)]
mod tests {
    use mithril_common::test::TempDir;

    use super::*;

    #[test]
    fn validate_refuses_use_leios_before_cardano_node_11_2_0() {
        let args = Cli::parse_from(["", "--use-leios", "--cardano-node-version", "11.1.3"]);

        args.validate().expect_err("should refuse the Leios mode");
    }

    #[test]
    fn validate_refuses_use_leios_with_a_hard_fork_after_epoch_0() {
        let args = Cli::parse_from([
            "",
            "--use-leios",
            "--cardano-node-version",
            "11.2.0",
            "--cardano-hard-fork-latest-era-at-epoch",
            "2",
        ]);

        args.validate().expect_err("should refuse the Leios mode");
    }

    #[test]
    fn validate_accepts_use_leios_from_cardano_node_11_2_0_at_epoch_0() {
        let args = Cli::parse_from(["", "--use-leios", "--cardano-node-version", "11.2.0"]);

        args.validate().unwrap();
    }

    #[test]
    fn leios_mode_defaults_slot_and_epoch_lengths_and_active_slots_coefficient() {
        let plain = Cli::parse_from([""]).cardano_devnet;
        let leios =
            Cli::parse_from(["", "--use-leios", "--cardano-node-version", "11.2.0"]).cardano_devnet;
        let leios_overridden = Cli::parse_from([
            "",
            "--use-leios",
            "--cardano-node-version",
            "11.2.0",
            "--cardano-slot-length",
            "0.5",
            "--cardano-epoch-length",
            "60",
            "--cardano-active-slots-coeff",
            "0.3",
        ])
        .cardano_devnet;

        assert_eq!(plain.cardano_slot_length(), 0.10);
        assert_eq!(plain.cardano_epoch_length(), 30.0);
        assert_eq!(plain.cardano_active_slots_coeff(), 1.0);
        assert_eq!(leios.cardano_slot_length(), 0.10);
        assert_eq!(leios.cardano_epoch_length(), 300.0);
        assert_eq!(leios.cardano_active_slots_coeff(), 0.1);
        assert_eq!(leios.leios.leios_load_tps, 30);
        assert_eq!(leios_overridden.cardano_slot_length(), 0.5);
        assert_eq!(leios_overridden.cardano_epoch_length(), 60.0);
        assert_eq!(leios_overridden.cardano_active_slots_coeff(), 0.3);
    }

    #[test]
    fn leios_devnet_args_are_none_when_the_leios_mode_is_off() {
        let args = Cli::parse_from(["", "--leios-load-duration", "60"]).cardano_devnet;

        assert_eq!(args.leios.devnet_args(), None);
    }

    #[test]
    fn leios_devnet_args_hold_the_command_line_settings_in_leios_mode() {
        let args = Cli::parse_from([
            "",
            "--use-leios",
            "--leios-load-duration",
            "60",
            "--leios-load-tps",
            "10",
            "--leios-announcement-period-ms",
            "50",
            "--leios-vote-period-ms",
            "100",
            "--leios-diffusion-period-ms",
            "150",
        ])
        .cardano_devnet;

        assert_eq!(
            args.leios.devnet_args(),
            Some(LeiosDevnetArgs {
                leios_load_duration: Some(60),
                leios_load_tps: 10,
                leios_announcement_period_ms: Some(50),
                leios_vote_period_ms: Some(100),
                leios_diffusion_period_ms: Some(150),
            })
        );
    }

    #[test]
    fn create_workdir_creates_its_missing_parent_directories() {
        let work_dir = TempDir::create(
            "e2e-main",
            "create_workdir_creates_its_missing_parent_directories",
        )
        .join("missing-parent")
        .join("work-dir");

        create_workdir_if_not_exist_clean_otherwise(&work_dir).unwrap();

        assert!(work_dir.is_dir());
    }

    #[test]
    fn default_scenario_is_full_with_expected_signed_entity_types() {
        assert_eq!(
            ScenarioArgs::default(),
            ScenarioArgs::Full {
                check_client_cli_snapshot_converter: false,
                signed_entity_types: DEFAULT_SIGNED_ENTITY_TYPES
                    .split(',')
                    .map(String::from)
                    .collect(),
            }
        )
    }

    #[test]
    fn app_result_exit_code() {
        let expected_exit_code = ExitCode::SUCCESS;
        let exit_code = AppResult::Success().exit_code();
        assert_eq!(expected_exit_code, exit_code);

        let expected_exit_code = ExitCode::FAILURE;
        let exit_code = AppResult::UnretryableError(anyhow::anyhow!("an error")).exit_code();
        assert_eq!(expected_exit_code, exit_code);

        let expected_exit_code = ExitCode::from(2);
        let exit_code = AppResult::RetryableError(anyhow::anyhow!("an error")).exit_code();
        assert_eq!(expected_exit_code, exit_code);

        let expected_exit_code = ExitCode::FAILURE;
        let exit_code = AppResult::Cancelled(anyhow::anyhow!("an error")).exit_code();
        assert_eq!(expected_exit_code, exit_code);
    }

    #[test]
    fn app_result_conversion() {
        assert!(matches!(AppResult::from(Ok(())), AppResult::Success()));

        assert!(matches!(
            AppResult::from(Err(anyhow!(RetryableDevnetError("an error".to_string())))),
            AppResult::RetryableError(_)
        ));

        assert!(matches!(
            AppResult::from(Err(anyhow!("an error"))),
            AppResult::UnretryableError(_)
        ));

        assert!(matches!(
            AppResult::from(Err(anyhow!(SignalError("an error".to_string())))),
            AppResult::Cancelled(_)
        ));
    }

    #[test]
    fn validate_refuses_a_hard_fork_epoch_above_zero_before_cardano_node_11_2_0() {
        let args = Cli::parse_from([
            "",
            "--cardano-node-version",
            "11.1.3",
            "--cardano-hard-fork-latest-era-at-epoch",
            "2",
        ]);

        let error = args.validate().unwrap_err().to_string();

        assert!(error.contains("11.2.0"), "unexpected error: {error}");
    }

    #[test]
    fn validate_accepts_a_hard_fork_epoch_above_zero_from_cardano_node_11_2_0() {
        let args = Cli::parse_from([
            "",
            "--cardano-node-version",
            "11.2.0",
            "--cardano-hard-fork-latest-era-at-epoch",
            "2",
        ]);

        args.validate().unwrap();
    }

    #[test]
    fn validate_accepts_a_hard_fork_epoch_above_zero_from_a_cardano_node_11_2_0_pre_release() {
        let args = Cli::parse_from([
            "",
            "--cardano-node-version",
            "11.2.0-pre",
            "--cardano-hard-fork-latest-era-at-epoch",
            "2",
        ]);

        args.validate().unwrap();
    }

    #[test]
    fn validate_accepts_the_default_hard_fork_epoch_before_cardano_node_11_2_0() {
        let args = Cli::parse_from(["", "--cardano-node-version", "11.1.3"]);

        args.validate().unwrap();
    }

    #[test]
    fn args_fails_validation() {
        let args = Cli::parse_from(["", "--number-of-aggregators", "2"]);
        args.validate().expect_err(
            "validate should fail with more than one aggregator if p2p network is not used",
        );

        let args = Cli::parse_from(["", "--use-relays", "--number-of-aggregators", "2"]);
        args.validate()
            .expect("validate should succeed with more than one aggregator if p2p network is used");
    }

    #[test]
    fn args_validation_requires_a_single_aggregate_signature_type_or_one_per_aggregator() {
        let args_with = |aggregate_signature_types: &str| {
            Cli::parse_from([
                "",
                "--use-relays",
                "--number-of-aggregators",
                "2",
                "--aggregate-signature-type",
                aggregate_signature_types,
            ])
        };

        args_with("Concatenation,IvcSnark,IvcSnark").validate().expect_err(
            "validate should fail with three aggregate signature types for two aggregators",
        );
        args_with("Concatenation,IvcSnark")
            .validate()
            .expect("validate should succeed with one aggregate signature type per aggregator");
        args_with("IvcSnark")
            .validate()
            .expect("validate should succeed with a single aggregate signature type");
    }
}
