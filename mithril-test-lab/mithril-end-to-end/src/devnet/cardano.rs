use anyhow::{Context, anyhow};
use slog_scope::info;
use std::fs::{self, File, read_to_string};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

use mithril_common::StdResult;
use mithril_common::entities::{BlockHash, PartyId, TransactionHash};

use crate::RetryableDevnetError;
use crate::utils::{ChildLoggerExt, file_utils};

#[derive(Debug, Clone, Default)]
pub struct Devnet {
    artifacts_dir: PathBuf,
    number_of_pool_nodes: u8,
    number_of_full_nodes: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolNode {
    pub db_path: PathBuf,
    pub socket_path: PathBuf,
    pub dmq_socket_path: PathBuf,
    pub pool_env_path: PathBuf,
    pub kes_secret_key_path: PathBuf,
    pub operational_certificate_path: PathBuf,
}

impl PoolNode {
    pub fn party_id(&self) -> StdResult<PartyId> {
        let content = fs::read_to_string(&self.pool_env_path).with_context(|| {
            format!(
                "error while reading party_id from file '{}'",
                self.pool_env_path.display(),
            )
        })?;
        let party_id = content
            .split('=')
            .nth(1)
            .ok_or(anyhow!("could not get party_id from string '{content}'"))?;

        Ok(party_id.trim().to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullNode {
    pub db_path: PathBuf,
    pub socket_path: PathBuf,
    pub dmq_socket_path: PathBuf,
    pub snapshot_converter_config_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevnetTopology {
    pub pool_nodes: Vec<PoolNode>,
    pub full_nodes: Vec<FullNode>,
}

#[derive(Debug, Clone)]
pub struct DevnetBootstrapArgs {
    pub devnet_scripts_dir: PathBuf,
    pub artifacts_target_dir: PathBuf,
    pub number_of_pool_nodes: u8,
    pub number_of_full_nodes: u8,
    pub cardano_slot_length: f64,
    pub cardano_epoch_length: f64,
    pub cardano_active_slots_coeff: f64,
    pub cardano_node_version: semver::Version,
    pub dmq_node_version: Option<String>,
    pub cardano_hard_fork_latest_era_at_epoch: u16,
    pub skip_cardano_bin_download: bool,
    pub cardano_binary_url: Option<String>,
    pub leios: Option<LeiosDevnetArgs>,
}

/// Settings of the Leios mode of the devnet
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeiosDevnetArgs {
    /// Duration of the transaction load (in s, the default of the devnet scripts if not set)
    pub leios_load_duration: Option<u32>,

    /// Rate of the transaction load (in transactions per second)
    pub leios_load_tps: u32,

    /// Length of the announcement period (in ms, the default of the devnet scripts if not set)
    pub leios_announcement_period_ms: Option<u32>,

    /// Length of the vote period (in ms, the default of the devnet scripts if not set)
    pub leios_vote_period_ms: Option<u32>,

    /// Length of the diffusion period (in ms, the default of the devnet scripts if not set)
    pub leios_diffusion_period_ms: Option<u32>,
}

impl LeiosDevnetArgs {
    /// Environment variables running the devnet scripts in Leios mode
    pub fn environment_variables(&self) -> Vec<(&'static str, String)> {
        let optional_variables = [
            ("LOAD_DURATION", self.leios_load_duration),
            (
                "LEIOS_ANNOUNCEMENT_PERIOD_MS",
                self.leios_announcement_period_ms,
            ),
            ("LEIOS_VOTE_PERIOD_MS", self.leios_vote_period_ms),
            ("LEIOS_DIFFUSION_PERIOD_MS", self.leios_diffusion_period_ms),
        ];

        [
            ("USE_LEIOS", "true".to_string()),
            ("LOAD_TPS", self.leios_load_tps.to_string()),
        ]
        .into_iter()
        .chain(
            optional_variables
                .into_iter()
                .filter_map(|(name, value)| value.map(|value| (name, value.to_string()))),
        )
        .collect()
    }
}

impl Devnet {
    /// First cardano-node version able to run the Dijkstra era
    pub const MIN_CARDANO_NODE_VERSION_WITH_DIJKSTRA: semver::Version =
        semver::Version::new(11, 2, 0);

    /// Whether a cardano-node version runs the Dijkstra era, whatever its pre-release suffix
    pub fn runs_dijkstra(cardano_node_version: &semver::Version) -> bool {
        semver::Version::new(
            cardano_node_version.major,
            cardano_node_version.minor,
            cardano_node_version.patch,
        ) >= Self::MIN_CARDANO_NODE_VERSION_WITH_DIJKSTRA
    }

    /// Whether a devnet starts in the Dijkstra era, i.e. runs it and hard forks to it at epoch 0
    pub fn starts_in_dijkstra(
        cardano_node_version: &semver::Version,
        cardano_hard_fork_latest_era_at_epoch: u16,
    ) -> bool {
        Self::runs_dijkstra(cardano_node_version) && cardano_hard_fork_latest_era_at_epoch == 0
    }

    fn build_command(&self, script_path: &Path) -> StdResult<Command> {
        let mut command = Command::new(script_path);
        command
            .current_dir(&self.artifacts_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        Ok(command)
    }

    pub async fn bootstrap(bootstrap_args: &DevnetBootstrapArgs) -> StdResult<Devnet> {
        let bootstrap_script = "devnet-mkfiles.sh";
        let bootstrap_script_path =
            file_utils::get_process_path(bootstrap_script, &bootstrap_args.devnet_scripts_dir)?;

        if bootstrap_args.artifacts_target_dir.exists() {
            fs::remove_dir_all(&bootstrap_args.artifacts_target_dir)
                .with_context(|| "Previous artifacts dir removal failed")?;
        }

        let mut bootstrap_command = Command::new(&bootstrap_script_path);
        bootstrap_command.env(
            "SKIP_CARDANO_BIN_DOWNLOAD",
            bootstrap_args.skip_cardano_bin_download.to_string(),
        );
        bootstrap_command.env(
            "ARTIFACTS_DIR",
            bootstrap_args.artifacts_target_dir.to_str().unwrap(),
        );
        bootstrap_command.env(
            "NUM_FULL_NODES",
            bootstrap_args.number_of_full_nodes.to_string(),
        );
        bootstrap_command.env(
            "NUM_POOL_NODES",
            bootstrap_args.number_of_pool_nodes.to_string(),
        );
        bootstrap_command.env(
            "SLOT_LENGTH",
            bootstrap_args.cardano_slot_length.to_string(),
        );
        bootstrap_command.env(
            "EPOCH_LENGTH",
            bootstrap_args.cardano_epoch_length.to_string(),
        );
        bootstrap_command.env(
            "ACTIVE_SLOTS_COEFF",
            bootstrap_args.cardano_active_slots_coeff.to_string(),
        );
        bootstrap_command.env(
            "CARDANO_NODE_VERSION",
            bootstrap_args.cardano_node_version.to_string(),
        );
        bootstrap_command.env(
            "CARDANO_HARD_FORK_LATEST_ERA_AT_EPOCH",
            bootstrap_args.cardano_hard_fork_latest_era_at_epoch.to_string(),
        );

        if let Some(dmq_node_version) = &bootstrap_args.dmq_node_version {
            bootstrap_command.env("DMQ_NODE_VERSION", dmq_node_version);
        } else {
            bootstrap_command.env("SKIP_DMQ_BIN_DOWNLOAD", "true");
        }

        if let Some(cardano_binary_url) = &bootstrap_args.cardano_binary_url {
            bootstrap_command.env("CARDANO_BINARY_URL", cardano_binary_url);
        }

        if let Some(leios) = &bootstrap_args.leios {
            bootstrap_command.envs(leios.environment_variables());
        }

        bootstrap_command
            .current_dir(&bootstrap_args.devnet_scripts_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        info!("Bootstrapping the Devnet"; "script" => &bootstrap_script_path.display());

        let exit_status = bootstrap_command
            .spawn()
            .with_context(|| format!("{bootstrap_script} failed to start"))?
            .wait_forwarding_output_to_slog_scope(bootstrap_script)
            .await
            .with_context(|| format!("{bootstrap_script} failed to run"))?;
        match exit_status.code() {
            Some(0) => Ok(Devnet {
                artifacts_dir: bootstrap_args.artifacts_target_dir.to_owned(),
                number_of_pool_nodes: bootstrap_args.number_of_pool_nodes,
                number_of_full_nodes: bootstrap_args.number_of_full_nodes,
            }),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Bootstrap devnet exited with status code: {code}"
            )))),
            None => Err(anyhow!("Bootstrap devnet terminated by signal")),
        }
    }

    /// Factory for test purposes
    #[cfg(test)]
    pub fn new(artifacts_dir: PathBuf, number_of_pool_nodes: u8, number_of_full_nodes: u8) -> Self {
        Self {
            artifacts_dir,
            number_of_pool_nodes,
            number_of_full_nodes,
        }
    }

    pub fn artifacts_dir(&self) -> PathBuf {
        self.artifacts_dir.clone()
    }

    pub fn mithril_era_marker_address_path(&self) -> PathBuf {
        self.artifacts_dir.join("addresses").join("mithril-era.addr")
    }

    pub fn mithril_era_marker_address(&self) -> StdResult<String> {
        let mut mithril_era_marker_address_file =
            File::open(self.mithril_era_marker_address_path())?;
        let mut mithril_era_marker_address_buffer = Vec::new();
        mithril_era_marker_address_file.read_to_end(&mut mithril_era_marker_address_buffer)?;

        String::from_utf8(mithril_era_marker_address_buffer)
            .with_context(|| "Failed to read mithril era marker address file")
    }

    pub fn protocol_configuration_marker_address_path(&self) -> PathBuf {
        self.artifacts_dir.join("addresses").join("protocol-config.addr")
    }

    pub fn protocol_configuration_marker_address(&self) -> StdResult<String> {
        let mut marker_address_file =
            File::open(self.protocol_configuration_marker_address_path())?;
        let mut marker_address_buffer = Vec::new();
        marker_address_file.read_to_end(&mut marker_address_buffer)?;

        String::from_utf8(marker_address_buffer)
            .with_context(|| "Failed to read protocol configuration marker address file")
    }

    pub fn mithril_payments_transaction_hashes_path(&self) -> PathBuf {
        self.artifacts_dir.join("transaction-hashes.txt")
    }

    /// Ids of the transactions submitted by the payment script, computed by cardano-cli, empty before any payment
    pub fn mithril_payments_transaction_hashes(&self) -> StdResult<Vec<TransactionHash>> {
        Self::read_hashes(&self.mithril_payments_transaction_hashes_path())
    }

    /// Path of the `sub-transaction-hashes.txt` file where the payment script writes the ids of the sub-transactions it nests
    pub fn mithril_payments_sub_transaction_hashes_path(&self) -> PathBuf {
        self.artifacts_dir.join("sub-transaction-hashes.txt")
    }

    /// Ids of the sub-transactions submitted by the payment script, computed by cardano-cli, empty when the devnet never ran in Dijkstra
    pub fn mithril_payments_sub_transaction_hashes(&self) -> StdResult<Vec<TransactionHash>> {
        Self::read_hashes(&self.mithril_payments_sub_transaction_hashes_path())
    }

    fn read_hashes(path: &Path) -> StdResult<Vec<String>> {
        if !path.exists() {
            return Ok(vec![]);
        }

        Ok(read_to_string(path)
            .with_context(|| format!("Failed to read the hashes file {}", path.display()))?
            .lines()
            .map(String::from)
            .collect())
    }

    pub fn mithril_payments_block_hashes_path(&self) -> PathBuf {
        self.artifacts_dir.join("block-hashes.txt")
    }

    pub fn mithril_payments_block_hashes(&self) -> StdResult<Vec<BlockHash>> {
        let block_hashes = read_to_string(self.mithril_payments_block_hashes_path())?
            .lines()
            .map(String::from)
            .collect();

        Ok(block_hashes)
    }

    pub fn cardano_cli_path(&self) -> PathBuf {
        self.artifacts_dir.join("cardano-cli")
    }

    pub fn topology(&self) -> DevnetTopology {
        let pool_nodes = (1..=self.number_of_pool_nodes)
            .map(|n| PoolNode {
                db_path: self.artifacts_dir.join(format!("node-pool{n}/db")),
                socket_path: self.artifacts_dir.join(format!("node-pool{n}/ipc/node.sock")),
                dmq_socket_path: self.artifacts_dir.join(format!("node-pool{n}/ipc/dmq.node.sock")),
                pool_env_path: self.artifacts_dir.join(format!("node-pool{n}/pool.env")),
                kes_secret_key_path: self
                    .artifacts_dir
                    .join(format!("node-pool{n}/shelley/kes.skey")),
                operational_certificate_path: self
                    .artifacts_dir
                    .join(format!("node-pool{n}/shelley/opcert.cert")),
            })
            .collect::<Vec<_>>();
        let full_nodes = (1..=self.number_of_full_nodes)
            .map(|n| FullNode {
                db_path: self.artifacts_dir.join(format!("node-full{n}/db")),
                socket_path: self.artifacts_dir.join(format!("node-full{n}/ipc/node.sock")),
                dmq_socket_path: self.artifacts_dir.join(format!("node-full{n}/ipc/dmq.node.sock")),
                snapshot_converter_config_path: self
                    .artifacts_dir
                    .join(format!("node-full{n}/snapshot-converter-config.json")),
            })
            .collect::<Vec<_>>();

        DevnetTopology {
            pool_nodes,
            full_nodes,
        }
    }

    pub async fn run(&self) -> StdResult<()> {
        let script_name = "start-cardano.sh";
        let run_script_path = self.artifacts_dir.join(script_name);
        let mut run_command = self.build_command(&run_script_path)?;

        info!("Starting the Cardano devnet"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to start the Cardano devnet")?
            .wait_forwarding_output_to_slog_scope(script_name)
            .await
            .with_context(|| "Error while starting the Cardano devnet")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Run Cardano devnet exited with status code: {code}"
            )))),
            None => Err(anyhow!("Run Cardano devnet terminated by signal")),
        }
    }

    pub async fn run_dmq(&self) -> StdResult<()> {
        let run_script = "start-dmq.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;

        info!("Starting the DMQ devnet"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to start the DMQ devnet")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while starting the DMQ devnet")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Run DMQ devnet exited with status code: {code}"
            )))),
            None => Err(anyhow!("Run DMQ devnet terminated by signal")),
        }
    }

    pub async fn stop(&self) -> StdResult<()> {
        let stop_script = "stop.sh";
        let stop_script_path = self.artifacts_dir.join(stop_script);
        let mut stop_command = self.build_command(&stop_script_path)?;

        info!("Stopping the Devnet"; "script" => &stop_script_path.display());

        let exit_status = stop_command
            .spawn()
            .with_context(|| "Failed to stop the devnet")?
            .wait_forwarding_output_to_slog_scope(stop_script)
            .await
            .with_context(|| "Error while stopping the devnet")?;
        match exit_status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!("Stop devnet exited with status code: {code}")),
            None => Err(anyhow!("Stop devnet terminated by signal")),
        }
    }

    pub async fn delegate_stakes(&self, delegation_round: u16) -> StdResult<()> {
        let run_script = "delegate.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;
        run_command.env("DELEGATION_ROUND", delegation_round.to_string());

        info!("Delegating stakes to the pools"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to delegate stakes to the pools")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while delegating stakes to the pools")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Delegating stakes exited with status code: {code}"
            )))),
            None => Err(anyhow!("Delegating stakes terminated by signal")),
        }
    }

    pub async fn write_era_marker(
        &self,
        target_path: &Path,
        additional_target_path: Option<&Path>,
    ) -> StdResult<()> {
        let run_script = "era-mithril.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;
        run_command.env("DATUM_FILE", target_path.to_str().unwrap());
        if let Some(additional_target_path) = additional_target_path {
            run_command.env(
                "ADDITIONAL_DATUM_FILE",
                additional_target_path.to_str().unwrap(),
            );
        }

        info!("Writing era marker on chain"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to write era marker on chain")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while writing era marker on chain")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Write era marker on chain exited with status code: {code}"
            )))),
            None => Err(anyhow!("Write era marker on chain terminated by signal")),
        }
    }

    pub async fn write_protocol_configuration_markers(&self, target_path: &Path) -> StdResult<()> {
        let run_script = "protocol-configuration.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;
        run_command.env("PROTOCOL_CONFIG_DATUM_FILE", target_path.to_str().unwrap());

        info!("Writing protocol configuration markers on chain"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to write protocol configuration markers on chain")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while writing protocol configuration markers on chain")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Write protocol configuration markers on chain exited with status code: {code}"
            )))),
            None => Err(anyhow!(
                "Write protocol configuration markers on chain terminated by signal"
            )),
        }
    }

    pub async fn generate_load(&self) -> StdResult<()> {
        let run_script = "load-mithril.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;

        info!("Starting the transaction load on the devnet"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to start the transaction load on the devnet")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while starting the transaction load on the devnet")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Transaction load exited with status code: {code}"
            )))),
            None => Err(anyhow!("Transaction load terminated by signal")),
        }
    }

    /// Path of the socket of the node started with [Devnet::start_restored_node].
    pub fn restored_node_socket_path(&self) -> PathBuf {
        self.artifacts_dir.join("node-restored/ipc/node.sock")
    }

    /// Starts in the background a full node on a database restored by the client, connected to
    /// the pools of the devnet.
    pub async fn start_restored_node(&self, restored_db_path: &Path) -> StdResult<()> {
        let run_script = "start-restored-node.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;
        run_command.env("RESTORED_DB_PATH", restored_db_path);

        info!("Starting a Cardano node on the restored database"; "script" => &run_script_path.display(), "restored_db_path" => &restored_db_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to start a Cardano node on the restored database")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while starting a Cardano node on the restored database")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(
                "Start Cardano node on the restored database exited with status code: {code}"
            )),
            None => Err(anyhow!(
                "Start Cardano node on the restored database terminated by signal"
            )),
        }
    }

    /// Stops the node started with [Devnet::start_restored_node] and waits for its exit, which
    /// frees the restored database for the next restoration.
    pub async fn stop_restored_node(&self) -> StdResult<()> {
        let run_script = "stop-restored-node.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;

        info!("Stopping the Cardano node on the restored database"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to stop the Cardano node on the restored database")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while stopping the Cardano node on the restored database")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(
                "Stop Cardano node on the restored database exited with status code: {code}"
            )),
            None => Err(anyhow!(
                "Stop Cardano node on the restored database terminated by signal"
            )),
        }
    }

    pub async fn transfer_funds(&self) -> StdResult<()> {
        let run_script = "payment-mithril.sh";
        let run_script_path = self.artifacts_dir.join(run_script);
        let mut run_command = self.build_command(&run_script_path)?;
        run_command.env("PAYMENT_ITERATIONS", "5");

        info!("Transferring some funds on chain"; "script" => &run_script_path.display());

        let status = run_command
            .spawn()
            .with_context(|| "Failed to transfer funds on chain")?
            .wait_forwarding_output_to_slog_scope(run_script)
            .await
            .with_context(|| "Error while to transferring funds on chain")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(code) => Err(anyhow!(RetryableDevnetError(format!(
                "Transfer funds on chain exited with status code: {code}"
            )))),
            None => Err(anyhow!("Transfer funds on chain terminated by signal")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    fn leios_args() -> LeiosDevnetArgs {
        LeiosDevnetArgs {
            leios_load_duration: None,
            leios_load_tps: 30,
            leios_announcement_period_ms: None,
            leios_vote_period_ms: None,
            leios_diffusion_period_ms: None,
        }
    }

    #[test]
    fn leios_environment_variables_hold_only_the_mode_and_the_load_rate_without_optional_setting() {
        assert_eq!(
            leios_args().environment_variables(),
            vec![("USE_LEIOS", "true".to_string()), ("LOAD_TPS", "30".to_string()),]
        );
    }

    #[test]
    fn leios_environment_variables_hold_every_optional_setting_that_is_set() {
        let args = LeiosDevnetArgs {
            leios_load_duration: Some(60),
            leios_load_tps: 10,
            leios_announcement_period_ms: Some(50),
            leios_vote_period_ms: Some(100),
            leios_diffusion_period_ms: Some(150),
        };

        assert_eq!(
            args.environment_variables(),
            vec![
                ("USE_LEIOS", "true".to_string()),
                ("LOAD_TPS", "10".to_string()),
                ("LOAD_DURATION", "60".to_string()),
                ("LEIOS_ANNOUNCEMENT_PERIOD_MS", "50".to_string()),
                ("LEIOS_VOTE_PERIOD_MS", "100".to_string()),
                ("LEIOS_DIFFUSION_PERIOD_MS", "150".to_string()),
            ]
        );
    }

    #[test]
    fn runs_dijkstra_from_cardano_node_11_2_0_whatever_the_pre_release_suffix() {
        assert!(!Devnet::runs_dijkstra(
            &semver::Version::parse("11.1.3").unwrap()
        ));
        assert!(Devnet::runs_dijkstra(
            &semver::Version::parse("11.2.0").unwrap()
        ));
        assert!(Devnet::runs_dijkstra(
            &semver::Version::parse("11.2.0-pre").unwrap()
        ));
        assert!(Devnet::runs_dijkstra(
            &semver::Version::parse("11.2.1-pre").unwrap()
        ));
    }

    #[test]
    fn starts_in_dijkstra_from_cardano_node_11_2_0_with_a_hard_fork_at_epoch_0() {
        assert!(Devnet::starts_in_dijkstra(
            &semver::Version::new(11, 2, 0),
            0
        ));
    }

    #[test]
    fn does_not_start_in_dijkstra_before_cardano_node_11_2_0() {
        assert!(!Devnet::starts_in_dijkstra(
            &semver::Version::new(11, 1, 3),
            0
        ));
    }

    #[test]
    fn does_not_start_in_dijkstra_with_a_hard_fork_after_epoch_0() {
        assert!(!Devnet::starts_in_dijkstra(
            &semver::Version::new(11, 2, 0),
            2
        ));
    }

    use super::*;

    #[test]
    pub fn yield_empty_topology_with_0_nodes() {
        let devnet = Devnet::new(PathBuf::new(), 0, 0);
        let topology = devnet.topology();

        assert_eq!(0, topology.pool_nodes.len());
        assert_eq!(0, topology.full_nodes.len());
    }

    #[test]
    pub fn yield_complete_topology_with_12_pool_nodes() {
        let devnet = Devnet::new(PathBuf::new(), 12, 0);
        let topology = devnet.topology();

        assert_eq!(12, topology.pool_nodes.len());
    }

    #[test]
    pub fn yield_complete_topology_with_12_full_nodes() {
        let devnet = Devnet::new(PathBuf::new(), 0, 12);
        let topology = devnet.topology();

        assert_eq!(12, topology.full_nodes.len());
    }

    #[test]
    pub fn topology_path_leads_to_artifacts_subfolders() {
        let devnet = Devnet::new(PathBuf::from(r"test/path/"), 1, 1);

        assert_eq!(
            DevnetTopology {
                pool_nodes: vec![PoolNode {
                    db_path: PathBuf::from(r"test/path/node-pool1/db"),
                    socket_path: PathBuf::from(r"test/path/node-pool1/ipc/node.sock"),
                    dmq_socket_path: PathBuf::from(r"test/path/node-pool1/ipc/dmq.node.sock"),
                    pool_env_path: PathBuf::from(r"test/path/node-pool1/pool.env"),
                    kes_secret_key_path: PathBuf::from(r"test/path/node-pool1/shelley/kes.skey"),
                    operational_certificate_path: PathBuf::from(
                        r"test/path/node-pool1/shelley/opcert.cert"
                    ),
                },],
                full_nodes: vec![FullNode {
                    db_path: PathBuf::from(r"test/path/node-full1/db"),
                    socket_path: PathBuf::from(r"test/path/node-full1/ipc/node.sock"),
                    dmq_socket_path: PathBuf::from(r"test/path/node-full1/ipc/dmq.node.sock"),
                    snapshot_converter_config_path: PathBuf::from(
                        r"test/path/node-full1/snapshot-converter-config.json"
                    ),
                }]
            },
            devnet.topology()
        );
    }
}
