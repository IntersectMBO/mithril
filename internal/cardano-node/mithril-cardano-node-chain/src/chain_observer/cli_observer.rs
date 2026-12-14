use anyhow::{Context, anyhow};
use async_trait::async_trait;
use rand_core::RngCore;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use tokio::process::Command;

use mithril_common::crypto_helper::KesPeriod;
use mithril_common::entities::{BlockNumber, ChainPoint, Epoch, SlotNumber, StakeDistribution};
use mithril_common::{CardanoNetwork, StdResult};

use crate::entities::{ChainAddress, TxDatum};

use super::PallasChainObserver;
use super::interface::{ChainObserver, ChainObserverError};

const CARDANO_ERA: &str = "latest";

/// `CliRunner` trait defines the asynchronous methods
/// for interaction with the Cardano CLI.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait CliRunner {
    /// Launches a UTxO.
    async fn launch_utxo(&self, address: &str) -> StdResult<String>;
    /// Launches the era info.
    async fn launch_era(&self) -> StdResult<String>;
    /// Launches the epoch info.
    async fn launch_epoch(&self) -> StdResult<String>;
    /// Launches the chain point.
    async fn launch_chain_point(&self) -> StdResult<String>;
    /// Launches the kes period.
    async fn launch_kes_period(&self) -> StdResult<(String, u64)>;
}

/// A runner able to request data from a Cardano node using the
/// [Cardano Cli](https://docs.cardano.org/getting-started/use-cli).
#[derive(Clone, Debug)]
pub struct CardanoCliRunner {
    cli_path: PathBuf,
    socket_path: PathBuf,
    network: CardanoNetwork,
}

impl CardanoCliRunner {
    /// CardanoCliRunner factory
    pub fn new(cli_path: PathBuf, socket_path: PathBuf, network: CardanoNetwork) -> Self {
        Self {
            cli_path,
            socket_path,
            network,
        }
    }

    fn random_out_file() -> StdResult<PathBuf> {
        let mut rng = rand_core::OsRng;
        let dir = std::env::temp_dir().join("cardano-cli-runner");
        if !dir.exists() {
            fs::create_dir_all(&dir)?;
        }
        Ok(dir.join(format!("{}.out", rng.next_u64())))
    }

    fn command_for_utxo(&self, address: &str, out_file: PathBuf) -> Command {
        let mut command = self.get_command();
        command
            .arg(CARDANO_ERA)
            .arg("query")
            .arg("utxo")
            .arg("--address")
            .arg(address)
            .arg("--out-file")
            .arg(out_file);
        self.post_config_command(&mut command);

        command
    }

    fn command_for_era(&self) -> Command {
        let mut command = self.get_command();
        command.arg(CARDANO_ERA).arg("query").arg("tip");
        self.post_config_command(&mut command);

        command
    }

    fn command_for_epoch(&self) -> Command {
        let mut command = self.get_command();
        command.arg(CARDANO_ERA).arg("query").arg("tip");
        self.post_config_command(&mut command);

        command
    }

    fn command_for_chain_point(&self) -> Command {
        let mut command = self.get_command();
        command.arg(CARDANO_ERA).arg("query").arg("tip");
        self.post_config_command(&mut command);

        command
    }

    fn command_for_kes_period(&self) -> Command {
        let mut command = self.get_command();
        command.arg(CARDANO_ERA).arg("query").arg("tip");
        self.post_config_command(&mut command);

        command
    }

    fn get_command(&self) -> Command {
        let mut command = Command::new(&self.cli_path);
        command.env(
            "CARDANO_NODE_SOCKET_PATH",
            self.socket_path.to_string_lossy().as_ref(),
        );

        command
    }

    fn post_config_command<'a>(&'a self, command: &'a mut Command) -> &'a mut Command {
        match self.network {
            CardanoNetwork::MainNet => command.arg("--mainnet"),
            CardanoNetwork::TestNet(magic) => {
                command.args(vec!["--testnet-magic", &magic.to_string()])
            }
        }
    }

    /// Get slots per kes period
    ///
    /// This implementation is aligned with current value for the KES period on the testnet and mainnet networks of Cardano.
    /// If this value changes in the future, the implementation should be updated accordingly.
    /// The value can be retrieved in the 'slotsPerKESPeriod' field of the 'shelly-genesis.json' configuration file.
    fn get_slots_per_kes_period(&self) -> u64 {
        match self.network {
            CardanoNetwork::MainNet => 129600,
            CardanoNetwork::TestNet(1) => 129600,
            CardanoNetwork::TestNet(2) => 129600,
            CardanoNetwork::TestNet(_) => 129600,
        }
    }
}

#[async_trait]
impl CliRunner for CardanoCliRunner {
    async fn launch_utxo(&self, address: &str) -> StdResult<String> {
        let out_file = Self::random_out_file()?;
        let output = self.command_for_utxo(address, out_file.clone()).output().await?;

        if output.status.success() {
            Ok(fs::read_to_string(out_file)?.trim().to_string())
        } else {
            let message = String::from_utf8_lossy(&output.stderr);

            Err(anyhow!(
                "Error launching command {:?}, error = '{}'",
                self.command_for_utxo(address, out_file),
                message
            ))
        }
    }

    async fn launch_era(&self) -> StdResult<String> {
        let output = self.command_for_era().output().await?;

        if output.status.success() {
            Ok(std::str::from_utf8(&output.stdout)?.trim().to_string())
        } else {
            let message = String::from_utf8_lossy(&output.stderr);

            Err(anyhow!(
                "Error launching command {:?}, error = '{}'",
                self.command_for_era(),
                message
            ))
        }
    }

    async fn launch_epoch(&self) -> StdResult<String> {
        let output = self.command_for_epoch().output().await?;

        if output.status.success() {
            Ok(std::str::from_utf8(&output.stdout)?.trim().to_string())
        } else {
            let message = String::from_utf8_lossy(&output.stderr);

            Err(anyhow!(
                "Error launching command {:?}, error = '{}'",
                self.command_for_epoch(),
                message
            ))
        }
    }

    async fn launch_chain_point(&self) -> StdResult<String> {
        let output = self.command_for_chain_point().output().await?;

        if output.status.success() {
            Ok(std::str::from_utf8(&output.stdout)?.trim().to_string())
        } else {
            let message = String::from_utf8_lossy(&output.stderr);

            Err(anyhow!(
                "Error launching command {:?}, error = '{}'",
                self.command_for_chain_point(),
                message
            ))
        }
    }

    async fn launch_kes_period(&self) -> StdResult<(String, u64)> {
        let output = self.command_for_kes_period().output().await?;

        if output.status.success() {
            Ok((
                std::str::from_utf8(&output.stdout)?.trim().to_string(),
                self.get_slots_per_kes_period(),
            ))
        } else {
            let message = String::from_utf8_lossy(&output.stderr);

            Err(anyhow!(
                "Error launching command {:?}, error = '{}'",
                self.command_for_kes_period(),
                message
            ))
        }
    }
}

/// A CLI observer that reads epoch-bound stake snapshots directly from the node.
pub struct CardanoCliChainObserver {
    cli_runner: Box<dyn CliRunner + Send + Sync>,
    stake_observer: PallasChainObserver,
}

impl CardanoCliChainObserver {
    /// Create an observer with both clients configured for the same node.
    pub fn new(
        cli_runner: Box<dyn CliRunner + Send + Sync>,
        stake_observer: PallasChainObserver,
    ) -> Self {
        Self {
            cli_runner,
            stake_observer,
        }
    }
}

#[async_trait]
impl ChainObserver for CardanoCliChainObserver {
    async fn get_current_era(&self) -> Result<Option<String>, ChainObserverError> {
        let output = self
            .cli_runner
            .launch_era()
            .await
            .map_err(ChainObserverError::General)?;
        let v: Value = serde_json::from_str(&output)
            .with_context(|| format!("output was = '{output}'"))
            .map_err(ChainObserverError::InvalidContent)?;

        if let Value::String(era) = &v["era"] {
            Ok(Some(era.to_string()))
        } else {
            Ok(None)
        }
    }

    async fn get_current_epoch(&self) -> Result<Option<Epoch>, ChainObserverError> {
        let output = self
            .cli_runner
            .launch_epoch()
            .await
            .map_err(ChainObserverError::General)?;
        let v: Value = serde_json::from_str(&output)
            .with_context(|| format!("output was = '{output}'"))
            .map_err(ChainObserverError::InvalidContent)?;

        if let Value::Number(epoch) = &v["epoch"] {
            Ok(epoch.as_u64().map(Epoch))
        } else {
            Ok(None)
        }
    }

    async fn get_current_chain_point(&self) -> Result<Option<ChainPoint>, ChainObserverError> {
        let output = self
            .cli_runner
            .launch_chain_point()
            .await
            .map_err(ChainObserverError::General)?;
        let v: Value = serde_json::from_str(&output)
            .with_context(|| format!("output was = '{output}'"))
            .map_err(ChainObserverError::InvalidContent)?;

        if let Value::String(hash) = &v["hash"] {
            Ok(Some(ChainPoint {
                slot_number: SlotNumber(v["slot"].as_u64().unwrap_or_default()),
                block_number: BlockNumber(v["block"].as_u64().unwrap_or_default()),
                block_hash: hash.to_string(),
            }))
        } else {
            Ok(None)
        }
    }

    async fn get_current_datums(
        &self,
        address: &ChainAddress,
    ) -> Result<Vec<TxDatum>, ChainObserverError> {
        let output = self
            .cli_runner
            .launch_utxo(address)
            .await
            .map_err(ChainObserverError::General)?;

        let v: BTreeMap<String, Value> = serde_json::from_str(&output)
            .with_context(|| format!("output was = '{output}'"))
            .map_err(ChainObserverError::InvalidContent)?;

        Ok(v.values()
            .filter_map(|v| {
                v.get("inlineDatum")
                    .filter(|datum| !datum.is_null())
                    .map(|datum| TxDatum(datum.to_string()))
            })
            .collect())
    }

    async fn get_stake_distribution_for_epoch(
        &self,
        epoch: Epoch,
    ) -> Result<Option<StakeDistribution>, ChainObserverError> {
        // A rollback and re-advance can go unnoticed between two CLI tip queries.
        // Pallas reads the epoch and the snapshot from one acquired ledger state.
        self.stake_observer.get_stake_distribution_for_epoch(epoch).await
    }

    async fn get_current_kes_period(&self) -> Result<Option<KesPeriod>, ChainObserverError> {
        let dir = std::env::temp_dir().join("mithril_kes_period");
        fs::create_dir_all(&dir).map_err(|e| ChainObserverError::General(e.into()))?;
        let (output, slots_per_kes_period) = self
            .cli_runner
            .launch_kes_period()
            .await
            .map_err(ChainObserverError::General)?;
        if slots_per_kes_period == 0 {
            return Err(anyhow!("slots_per_kes_period must be greater than 0"))
                .with_context(|| "CardanoCliChainObserver failed to calculate kes period")?;
        }
        let first_left_curly_bracket_index = output.find('{').unwrap_or_default();
        let output_cleaned = output.split_at(first_left_curly_bracket_index).1;
        let v: Value = serde_json::from_str(output_cleaned)
            .with_context(|| format!("output was = '{output}'"))
            .map_err(ChainObserverError::InvalidContent)?;

        if let Value::Number(slot) = &v["slot"] {
            Ok(slot.as_u64().map(|slot| KesPeriod(slot / slots_per_kes_period)))
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use crate::test::test_cli_runner::{TestCliRunner, test_expected};

    use super::*;

    fn test_observer() -> CardanoCliChainObserver {
        CardanoCliChainObserver::new(
            Box::new(TestCliRunner),
            PallasChainObserver::new("node.socket".as_ref(), CardanoNetwork::TestNet(10)),
        )
    }

    macro_rules! assert_cli_command {
        ($command:expr, $expected_shell:expr, envs: $envs:expr) => {
            let cmd = $command;
            let std_cmd = cmd.as_std();
            let cmd_display = format!("{std_cmd:?}");
            assert!(
                cmd_display.contains($expected_shell),
                "Command shell does not contains expected content\n  full command shell: '{cmd_display}'\n  expect to contains: {}'",
                $expected_shell
            );
            let cmd_envs: Vec<(&OsStr, Option<&OsStr>)> = std_cmd.get_envs().collect();
            assert_eq!(cmd_envs, $envs);
        };
    }

    #[tokio::test]
    async fn test_get_current_era() {
        let observer = test_observer();
        let era = observer.get_current_era().await.unwrap().unwrap();

        assert_eq!(test_expected::launch_era::ERA.to_string(), era);
    }

    #[tokio::test]
    async fn test_get_current_epoch() {
        let observer = test_observer();
        let epoch = observer.get_current_epoch().await.unwrap().unwrap();

        assert_eq!(test_expected::launch_epoch::EPOCH, epoch);
    }

    #[tokio::test]
    async fn test_get_current_chain_point() {
        let observer = test_observer();
        let chain_point = observer.get_current_chain_point().await.unwrap().unwrap();

        assert_eq!(
            ChainPoint {
                slot_number: test_expected::launch_chain_point::SLOT_NUMBER,
                block_number: test_expected::launch_chain_point::BLOCK_NUMBER,
                block_hash: test_expected::launch_chain_point::BLOCK_HASH.to_string(),
            },
            chain_point
        );
    }

    #[tokio::test]
    async fn test_cli_testnet_runner() {
        let runner = CardanoCliRunner::new(
            PathBuf::from("cardano-cli"),
            PathBuf::from("/tmp/whatever.sock"),
            CardanoNetwork::TestNet(10),
        );

        assert_cli_command!(
            runner.command_for_epoch(),
            r#""cardano-cli" "latest" "query" "tip" "--testnet-magic" "10""#,
            envs: vec![(OsStr::new("CARDANO_NODE_SOCKET_PATH"), Some(OsStr::new("/tmp/whatever.sock")))]
        );
    }

    #[tokio::test]
    async fn test_cli_mainnet_runner() {
        let runner = CardanoCliRunner::new(
            PathBuf::from("cardano-cli"),
            PathBuf::from("/tmp/whatever.sock"),
            CardanoNetwork::MainNet,
        );

        assert_cli_command!(
            runner.command_for_epoch(),
            r#""cardano-cli" "latest" "query" "tip" "--mainnet""#,
            envs: vec![(OsStr::new("CARDANO_NODE_SOCKET_PATH"), Some(OsStr::new("/tmp/whatever.sock")))]
        );
    }

    #[tokio::test]
    async fn test_get_current_datums() {
        let observer = test_observer();
        let address = "addrtest_123456".to_string();
        let datums = observer.get_current_datums(&address).await.unwrap();
        assert_eq!(
            vec![TxDatum(
                format!(
                    r#"{{"constructor":0,"fields":[{{"bytes":"{}"}}]}}"#,
                    test_expected::launch_utxo::BYTES
                )
                .to_string()
            )],
            datums
        );
    }

    #[tokio::test]
    async fn test_get_current_kes_period() {
        let observer = test_observer();
        let kes_period = observer.get_current_kes_period().await.unwrap().unwrap();
        assert_eq!(
            (test_expected::launch_chain_point::SLOT_NUMBER.0
                / test_expected::launch_kes_period::SLOTS_PER_KES_PERIOD),
            kes_period
        );
    }
}
