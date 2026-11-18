use std::sync::Arc;
use std::time::Duration;

use anyhow::anyhow;
use slog_scope::{info, warn};
use tokio::task::JoinSet;

use mithril_common::{
    StdResult,
    entities::{Epoch, SignedEntityTypeDiscriminants},
};

use crate::{
    AggregateSignatureType, Aggregator, MithrilInfrastructure, NodeVersion, RetryableDevnetError,
    toolkit::ScenarioToolkit,
    utils::{
        randomly_take_blocks_and_transactions_hashes,
        retrieve_blocks_transactions_from_immutable_files,
    },
};

pub struct FullScenario {
    toolkit: ScenarioToolkit,
    infrastructure: Arc<MithrilInfrastructure>,
    is_signing_cardano_transactions: bool,
    is_signing_cardano_blocks_transactions: bool,
    is_signing_cardano_stake_distribution: bool,
    is_signing_cardano_database: bool,
    check_client_cli_snapshot_converter: bool,
    next_era: Option<String>,
    regenesis_on_era_switch: bool,
}

impl FullScenario {
    /// Number of epochs between the start of the protocol parameters update and its activation
    const PROTOCOL_PARAMETERS_UPDATE_LEAD_EPOCHS: u64 = 3;

    /// Number of epochs between the start of the protocol parameters update and its activation on
    /// a fast network, long enough for the devnet scripts to retry a lost transaction
    const PROTOCOL_PARAMETERS_UPDATE_LEAD_EPOCHS_ON_FAST_NETWORK: u64 = 6;

    /// Epoch duration below which a network is fast: a transaction retry of the devnet scripts
    /// spans a significant part of an epoch
    const FAST_NETWORK_MAX_EPOCH_DURATION: Duration = Duration::from_secs(30);

    /// Number of epochs to wait once the protocol parameters are activated, so that the new
    /// protocol parameters and the new stake distribution are used a few times
    const EPOCHS_TO_WAIT_AFTER_PROTOCOL_PARAMETERS_ACTIVATION: u64 = 3;

    pub fn new(
        toolkit: ScenarioToolkit,
        infrastructure: Arc<MithrilInfrastructure>,
        signed_entity_types: Vec<String>,
        check_client_cli_snapshot_converter: bool,
        next_era: Option<String>,
        regenesis_on_era_switch: bool,
    ) -> Self {
        let is_signing_cardano_blocks_transactions = {
            let contains_cardano_blocks_transactions = signed_entity_types
                .contains(&SignedEntityTypeDiscriminants::CardanoBlocksTransactions.to_string());

            if contains_cardano_blocks_transactions
                && !infrastructure.can_certify_cardano_blocks_transactions()
            {
                warn!(
                    "Aggregator(s) version below 0.8.25 or Signer(s) version below 0.3.18, skipping CardanoBlocksTransactions checks"
                );
                false
            } else {
                contains_cardano_blocks_transactions
            }
        };

        Self {
            infrastructure,
            toolkit,
            is_signing_cardano_transactions: signed_entity_types
                .contains(&SignedEntityTypeDiscriminants::CardanoTransactions.to_string()),
            is_signing_cardano_blocks_transactions,
            is_signing_cardano_stake_distribution: signed_entity_types
                .contains(&SignedEntityTypeDiscriminants::CardanoStakeDistribution.to_string()),
            is_signing_cardano_database: signed_entity_types
                .contains(&SignedEntityTypeDiscriminants::CardanoDatabase.to_string()),
            check_client_cli_snapshot_converter,
            next_era,
            regenesis_on_era_switch,
        }
    }

    pub async fn run(self) -> StdResult<()> {
        let mut join_set = JoinSet::new();
        let spec = Arc::new(self);

        if spec.infrastructure.chains_follower_aggregators() {
            info!("Starting chained followers");
            let spec_clone = spec.clone();
            join_set.spawn(async move { spec_clone.start_chained_follower_aggregators().await });
        }

        // Transfer some funds on the devnet to have some Cardano transactions to sign.
        // This step needs to be executed early in the process so that the transactions are available
        // for signing in the penultimate immutable chunk before the end of the test.
        // As we get closer to the tip of the chain when signing, we'll be able to relax this constraint.
        spec.toolkit.exec.transfer_funds(spec.infrastructure.devnet()).await?;

        info!("Bootstrapping leader aggregator");
        spec.bootstrap_leader_aggregator(&spec.infrastructure).await?;

        if !spec.infrastructure.chains_follower_aggregators() {
            info!("Starting followers");
            for follower_aggregator in spec.infrastructure.follower_aggregators() {
                follower_aggregator.serve().await?;
            }
        }

        let start_epoch = spec
            .infrastructure
            .chain_observer()
            .get_current_epoch()
            .await?
            .unwrap_or_default();

        info!("Running scenarios");
        for index in 0..spec.infrastructure.aggregators().len() {
            let spec_clone = spec.clone();
            join_set.spawn(async move {
                let infrastructure = &spec_clone.infrastructure;

                spec_clone
                    .run_scenario(
                        infrastructure.aggregator(index),
                        start_epoch,
                        infrastructure,
                    )
                    .await
            });
        }

        while let Some(res) = join_set.join_next().await {
            res??;
        }

        Ok(())
    }

    /// Start the chained follower aggregators in order, each joining the network a configurable
    /// number of epochs after the epoch at which the aggregator it follows started.
    async fn start_chained_follower_aggregators(&self) -> StdResult<()> {
        let start_epoch_offset =
            self.infrastructure.chain_follower_aggregators_start_epoch_offset();
        let mut source_start_epoch = self.infrastructure.leader_start_epoch();

        for index in 1..self.infrastructure.aggregators().len() {
            let aggregator = self.infrastructure.aggregator(index);
            self.toolkit
                .wait
                .for_aggregator_at_target_epoch(
                    aggregator,
                    source_start_epoch + start_epoch_offset,
                    format!(
                        "epoch at which the chained follower {} joins the network",
                        aggregator.name()
                    ),
                )
                .await?;
            aggregator.serve().await?;
            source_start_epoch = aggregator
                .chain_observer()
                .get_current_epoch()
                .await?
                .unwrap_or_default();
        }

        Ok(())
    }

    pub async fn bootstrap_leader_aggregator(
        &self,
        infrastructure: &MithrilInfrastructure,
    ) -> StdResult<()> {
        let leader_aggregator = infrastructure.leader_aggregator();

        self.toolkit.wait.for_enough_immutable(leader_aggregator).await?;
        let chain_observer = leader_aggregator.chain_observer();
        let start_epoch = chain_observer.get_current_epoch().await?.unwrap_or_default();

        // Wait 2 epochs after start epoch for the aggregator to be able to bootstrap a genesis certificate
        let mut target_epoch = start_epoch + 2;
        self.toolkit
            .wait
            .for_aggregator_at_target_epoch(
                leader_aggregator,
                target_epoch,
                "minimal epoch for the aggregator to be able to bootstrap genesis certificate"
                    .to_string(),
            )
            .await?;
        self.toolkit
            .exec
            .bootstrap_genesis_certificate(leader_aggregator)
            .await?;
        self.toolkit.wait.for_epoch_settings(leader_aggregator).await?;

        // Wait 2 epochs before changing stake distribution, so that we use at least one original stake distribution
        target_epoch += 2;
        self.toolkit
            .wait
            .for_aggregator_at_target_epoch(
                leader_aggregator,
                target_epoch,
                "epoch after which the stake distribution will change".to_string(),
            )
            .await?;

        // Delegate some stakes to pools
        let delegation_round = 1;
        self.toolkit
            .exec
            .delegate_stakes_to_pools(infrastructure.devnet(), delegation_round)
            .await?;

        Ok(())
    }

    pub async fn run_scenario(
        &self,
        aggregator: &Aggregator,
        start_epoch: Epoch,
        infrastructure: &MithrilInfrastructure,
    ) -> StdResult<()> {
        // Wait 2 epochs before changing protocol parameters
        let mut target_epoch = start_epoch + 2;
        self.toolkit
            .wait
            .for_aggregator_at_target_epoch(
                aggregator,
                target_epoch,
                "epoch after which the protocol parameters will change".to_string(),
            )
            .await?;

        let protocol_parameters_activation_epoch = self
            .update_network_protocol_parameters(aggregator, infrastructure, target_epoch)
            .await?;

        // Start the transaction load of the Leios mode after the last transaction written on chain by the scenario:
        // the load delays the other transactions, which would break the timing of the steps above
        if infrastructure.use_leios() && aggregator.is_leader() {
            self.toolkit.exec.generate_load(infrastructure.devnet()).await?;
        }

        target_epoch = protocol_parameters_activation_epoch
            + Self::EPOCHS_TO_WAIT_AFTER_PROTOCOL_PARAMETERS_ACTIVATION;
        self.toolkit.wait.for_aggregator_at_target_epoch(
            aggregator,
            target_epoch,
            "epoch after which the certificate chain will be long enough to catch most common troubles with stake distribution and protocol parameters".to_string(),
        )
        .await?;

        // Verify that artifacts are produced and signed correctly
        let mut target_epoch = if self.is_waiting_for_a_compatible_genesis(aggregator) {
            info!(
                "Deferring artifact verification of {} to after the era switch re-genesis",
                aggregator.name()
            );
            target_epoch
        } else {
            self.verify_certificates_use_updated_protocol_parameters(
                target_epoch,
                aggregator,
                infrastructure,
            )
            .await?;
            self.verify_artifacts_production(target_epoch, aggregator, infrastructure)
                .await?
        };

        // Verify that artifacts are produced and signed correctly after era switch
        if let Some(next_era) = &self.next_era {
            // Switch to next era
            if aggregator.is_leader() {
                infrastructure.register_switch_to_next_era(next_era).await?;
            }
            target_epoch += 2;
            self.toolkit
                .wait
                .for_aggregator_at_target_epoch(
                    aggregator,
                    target_epoch,
                    "epoch after which the era switch will have triggered".to_string(),
                )
                .await?;

            // Proceed to a re-genesis of the certificate chain, on the leader only since the
            // followers catch the new genesis up through their certificate chain synchronization
            if self.regenesis_on_era_switch {
                if aggregator.is_leader() {
                    self.toolkit.exec.bootstrap_genesis_certificate(aggregator).await?;
                }
                target_epoch += 3;
                self.toolkit
                    .wait
                    .for_aggregator_at_target_epoch(
                        aggregator,
                        target_epoch,
                        "epoch after which the re-genesis on era switch will be completed"
                            .to_string(),
                    )
                    .await?;
            }

            // Verify that artifacts are produced and signed correctly
            self.verify_certificates_use_updated_protocol_parameters(
                target_epoch,
                aggregator,
                infrastructure,
            )
            .await?;
            self.verify_artifacts_production(target_epoch, aggregator, infrastructure)
                .await?;
        }

        // Check the ledger snapshot conversion step using utxo-hd snapshot-converter
        if self.check_client_cli_snapshot_converter {
            let mut client = infrastructure.build_client(aggregator).await?;
            self.toolkit
                .check
                .client_can_convert_the_ledger_snapshot(
                    &mut client,
                    aggregator.full_node(),
                    infrastructure.devnet().artifacts_dir(),
                    NodeVersion::new(infrastructure.cardano_node_version().clone()),
                )
                .await?;
        }

        Ok(())
    }

    /// Tell if the aggregator can not produce certificates before the era switch re-genesis
    /// provides a genesis certificate compatible with its aggregate signature type.
    ///
    /// A leader aggregator bootstraps its own compatible genesis certificate, so only a follower
    /// defers its certification.
    fn is_waiting_for_a_compatible_genesis(&self, aggregator: &Aggregator) -> bool {
        Self::defers_certification_to_a_re_genesis(CertificationDeferralConditions {
            is_leader_aggregator: aggregator.is_leader(),
            aggregate_signature_type: aggregator.aggregate_signature_type(),
            era_switch_with_regenesis_planned: self.next_era.is_some()
                && self.regenesis_on_era_switch,
        })
    }

    /// Update the protocol parameters of the network and return their activation epoch.
    ///
    /// An aggregator that does not write the update only computes the activation epoch, from the
    /// configuration of the leader aggregator that writes it.
    async fn update_network_protocol_parameters(
        &self,
        aggregator: &Aggregator,
        infrastructure: &MithrilInfrastructure,
        update_start_epoch: Epoch,
    ) -> StdResult<Epoch> {
        let updates_protocol_parameters =
            aggregator.is_leader() || aggregator.version().is_below("0.7.94");
        let protocol_parameters_writer = if updates_protocol_parameters {
            aggregator
        } else {
            infrastructure.leader_aggregator()
        };
        let is_protocol_parameters_update_written_on_chain =
            protocol_parameters_writer.is_reading_protocol_configurations_on_chain();
        let protocol_parameters_activation_epoch = update_start_epoch
            + Self::protocol_parameters_update_lead_epochs(
                self.toolkit.context.epoch_duration(),
                is_protocol_parameters_update_written_on_chain,
            );
        if updates_protocol_parameters {
            // Ensure the current epoch is certified
            // Given the time needed to restart the aggregator, a restart crossing an epoch
            // boundary before the current epoch is certified would create an unrecoverable
            // epoch gap and block the aggregator
            let current_epoch = aggregator
                .chain_observer()
                .get_current_epoch()
                .await?
                .ok_or(anyhow!("Current epoch is not available"))?;
            self.toolkit
                .check
                .certificate
                .is_creating_certificate_with_min_epoch(aggregator, current_epoch)
                .await?;

            // Write new protocol parameters a few epochs in the future to let time to nodes to properly switch to the new configuration
            self.toolkit
                .exec
                .update_protocol_parameters(
                    aggregator,
                    infrastructure,
                    protocol_parameters_activation_epoch,
                )
                .await?;

            if is_protocol_parameters_update_written_on_chain {
                let update_end_epoch = aggregator
                    .chain_observer()
                    .get_current_epoch()
                    .await?
                    .ok_or(anyhow!("Current epoch is not available"))?;
                Self::check_protocol_parameters_update_precedes_its_activation(
                    update_end_epoch,
                    protocol_parameters_activation_epoch,
                )?;
            }
        }

        Ok(protocol_parameters_activation_epoch)
    }

    /// Number of epochs between the start of the protocol parameters update and its activation.
    ///
    /// An update written on chain on a fast network gets a longer lead, so that the devnet scripts
    /// can retry a lost transaction before the activation epoch. A long epoch network, and an
    /// update applied by restarting the aggregator, keep a short lead to keep the run short.
    fn protocol_parameters_update_lead_epochs(
        epoch_duration: Duration,
        is_update_written_on_chain: bool,
    ) -> u64 {
        if is_update_written_on_chain && epoch_duration < Self::FAST_NETWORK_MAX_EPOCH_DURATION {
            Self::PROTOCOL_PARAMETERS_UPDATE_LEAD_EPOCHS_ON_FAST_NETWORK
        } else {
            Self::PROTOCOL_PARAMETERS_UPDATE_LEAD_EPOCHS
        }
    }

    /// Check that the protocol parameters update is written at least one full epoch before its
    /// activation epoch.
    ///
    /// The aggregator computes the protocol parameters of an epoch before it starts, so a later
    /// update makes the signers and the aggregator disagree and blocks the certification: the
    /// devnet must be restarted.
    fn check_protocol_parameters_update_precedes_its_activation(
        update_end_epoch: Epoch,
        activation_epoch: Epoch,
    ) -> StdResult<()> {
        if update_end_epoch + 1 >= activation_epoch {
            return Err(anyhow!(RetryableDevnetError(format!(
                "Protocol parameters update written at epoch {update_end_epoch} for activation epoch {activation_epoch}"
            ))));
        }

        Ok(())
    }

    fn defers_certification_to_a_re_genesis(conditions: CertificationDeferralConditions) -> bool {
        !conditions.is_leader_aggregator
            && conditions.aggregate_signature_type == AggregateSignatureType::IvcSnark
            && conditions.era_switch_with_regenesis_planned
    }

    /// Wait for the newest certificate to be at least of the epoch preceding the target epoch,
    /// which the aggregator has just completed, and to use the updated protocol parameters.
    async fn verify_certificates_use_updated_protocol_parameters(
        &self,
        target_epoch: Epoch,
        aggregator: &Aggregator,
        infrastructure: &MithrilInfrastructure,
    ) -> StdResult<()> {
        self.toolkit
            .check
            .certificate
            .is_creating_certificate_with_protocol_parameters(
                aggregator,
                target_epoch - 1,
                &Aggregator::updated_protocol_parameters(
                    infrastructure.most_constraining_aggregate_signature_type(),
                ),
            )
            .await
    }

    async fn verify_artifacts_production(
        &self,
        target_epoch: Epoch,
        aggregator: &Aggregator,
        infrastructure: &MithrilInfrastructure,
    ) -> StdResult<Epoch> {
        let mut client = infrastructure.build_client(aggregator).await?;

        let expected_epoch_min = target_epoch - 3;
        let immutable_files_directory = aggregator.db_directory().join("immutable");
        let blocks_transactions =
            retrieve_blocks_transactions_from_immutable_files(&immutable_files_directory)?;

        if self.is_signing_cardano_transactions || self.is_signing_cardano_blocks_transactions {
            let blocks_transactions_toolkit = &self.toolkit.check.cardano_blocks_transactions;
            blocks_transactions_toolkit.check_payments_hashes_are_in_blocks(
                &blocks_transactions,
                &infrastructure.devnet().mithril_payments_transaction_hashes()?,
                &infrastructure.devnet().mithril_payments_sub_transaction_hashes()?,
            )?;
            if infrastructure.devnet_starts_in_dijkstra() {
                blocks_transactions_toolkit
                    .check_blocks_contain_sub_transactions(&blocks_transactions)?;
            }
        }
        let (transaction_hashes, block_hashes) =
            randomly_take_blocks_and_transactions_hashes(&blocks_transactions, true);

        // Verify that the aggregator is still producing a certificate chain
        self.toolkit
            .check
            .certificate
            .is_creating_certificate_with_min_epoch(aggregator, expected_epoch_min)
            .await?;

        // Verify that mithril stake distribution artifacts are produced and signed correctly
        self.toolkit
            .check
            .mithril_stake_distribution
            .is_certified_and_verified(
                aggregator,
                &mut client,
                expected_epoch_min,
                infrastructure.signers().len(),
            )
            .await?;

        // Verify that Cardano database snapshot artifacts are produced and signed correctly
        if self.is_signing_cardano_database {
            self.toolkit
                .check
                .cardano_database
                .is_certified_and_verified(
                    aggregator,
                    &mut client,
                    infrastructure.client_ipfs_node(),
                    expected_epoch_min,
                    infrastructure.signers().len(),
                )
                .await?;
            if aggregator.is_leader() {
                if infrastructure.use_leios() {
                    self.toolkit.check.cardano_database.leios_closures_are_restored(
                        &client,
                        infrastructure.cardano_node_version(),
                    )?;
                }
                self.toolkit
                    .check
                    .cardano_database
                    .restored_node_follows_the_chain(
                        infrastructure.devnet(),
                        &client.cardano_database_v2_download_dir(),
                        aggregator.chain_observer().as_ref(),
                    )
                    .await?;
            }
        }

        // Verify that Cardano transactions artifacts are produced and signed correctly
        if self.is_signing_cardano_transactions {
            self.toolkit
                .check
                .cardano_transactions
                .is_certified_and_verified(
                    aggregator,
                    &mut client,
                    expected_epoch_min,
                    infrastructure.signers().len(),
                    transaction_hashes.clone(),
                )
                .await?;
        }

        // Verify that Cardano blocks transactions artifacts are produced and signed correctly
        if self.is_signing_cardano_blocks_transactions {
            self.toolkit
                .check
                .cardano_blocks_transactions
                .is_certified_and_verified(
                    aggregator,
                    &mut client,
                    expected_epoch_min,
                    infrastructure.signers().len(),
                    block_hashes.clone(),
                    transaction_hashes.clone(),
                )
                .await?;
        }

        // Verify that Cardano stake distribution artifacts are produced and signed correctly
        if self.is_signing_cardano_stake_distribution {
            {
                self.toolkit
                    .check
                    .cardano_stake_distribution
                    .is_certified_and_verified(
                        aggregator,
                        &mut client,
                        expected_epoch_min,
                        infrastructure.signers().len(),
                    )
                    .await?;
            }
        }

        Ok(target_epoch)
    }
}

/// Conditions determining whether an aggregator defers its certification to the re-genesis
/// following an era switch.
struct CertificationDeferralConditions {
    /// Whether the aggregator is the leader of the network.
    is_leader_aggregator: bool,
    /// The aggregate signature type of the aggregator.
    aggregate_signature_type: AggregateSignatureType,
    /// Whether the scenario plans an era switch followed by a re-genesis.
    era_switch_with_regenesis_planned: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_parameters_update_lead_is_6_epochs_on_a_fast_network() {
        assert_eq!(
            6,
            FullScenario::protocol_parameters_update_lead_epochs(Duration::from_secs(3), true)
        );
    }

    #[test]
    fn protocol_parameters_update_lead_is_3_epochs_when_restarting_the_aggregator() {
        assert_eq!(
            3,
            FullScenario::protocol_parameters_update_lead_epochs(Duration::from_secs(3), false)
        );
    }

    #[test]
    fn protocol_parameters_update_lead_is_3_epochs_from_the_fast_network_max_epoch_duration() {
        assert_eq!(
            3,
            FullScenario::protocol_parameters_update_lead_epochs(Duration::from_secs(30), true)
        );
    }

    #[test]
    fn protocol_parameters_update_lead_is_3_epochs_on_a_long_epoch_network() {
        assert_eq!(
            3,
            FullScenario::protocol_parameters_update_lead_epochs(Duration::from_secs(600), true)
        );
    }

    #[test]
    fn protocol_parameters_update_written_a_full_epoch_before_its_activation_is_accepted() {
        FullScenario::check_protocol_parameters_update_precedes_its_activation(
            Epoch(24),
            Epoch(26),
        )
        .unwrap();
    }

    #[test]
    fn protocol_parameters_update_written_the_epoch_before_its_activation_is_retryable() {
        let error = FullScenario::check_protocol_parameters_update_precedes_its_activation(
            Epoch(25),
            Epoch(26),
        )
        .unwrap_err();

        assert!(error.is::<RetryableDevnetError>());
    }

    #[test]
    fn protocol_parameters_update_written_at_its_activation_is_retryable() {
        let error = FullScenario::check_protocol_parameters_update_precedes_its_activation(
            Epoch(26),
            Epoch(26),
        )
        .unwrap_err();

        assert!(error.is::<RetryableDevnetError>());
    }

    #[test]
    fn protocol_parameters_update_written_after_its_activation_is_retryable() {
        let error = FullScenario::check_protocol_parameters_update_precedes_its_activation(
            Epoch(27),
            Epoch(26),
        )
        .unwrap_err();

        assert!(error.is::<RetryableDevnetError>());
    }

    #[test]
    fn only_an_ivc_snark_follower_defers_its_certification_to_a_planned_re_genesis() {
        assert!(FullScenario::defers_certification_to_a_re_genesis(
            CertificationDeferralConditions {
                is_leader_aggregator: false,
                aggregate_signature_type: AggregateSignatureType::IvcSnark,
                era_switch_with_regenesis_planned: true,
            }
        ));
        assert!(!FullScenario::defers_certification_to_a_re_genesis(
            CertificationDeferralConditions {
                is_leader_aggregator: true,
                aggregate_signature_type: AggregateSignatureType::IvcSnark,
                era_switch_with_regenesis_planned: true,
            }
        ));
        assert!(!FullScenario::defers_certification_to_a_re_genesis(
            CertificationDeferralConditions {
                is_leader_aggregator: false,
                aggregate_signature_type: AggregateSignatureType::IvcSnark,
                era_switch_with_regenesis_planned: false,
            }
        ));
        assert!(!FullScenario::defers_certification_to_a_re_genesis(
            CertificationDeferralConditions {
                is_leader_aggregator: false,
                aggregate_signature_type: AggregateSignatureType::Concatenation,
                era_switch_with_regenesis_planned: true,
            }
        ));
        assert!(!FullScenario::defers_certification_to_a_re_genesis(
            CertificationDeferralConditions {
                is_leader_aggregator: false,
                aggregate_signature_type: AggregateSignatureType::Snark,
                era_switch_with_regenesis_planned: true,
            }
        ));
    }
}
