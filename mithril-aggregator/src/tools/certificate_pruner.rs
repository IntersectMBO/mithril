use std::sync::Arc;

use anyhow::Context;
use async_trait::async_trait;
use slog::{Logger, info};

use mithril_common::StdResult;
use mithril_common::certificate_chain::CertificateVerifier;
use mithril_common::entities::{Certificate, Epoch};
use mithril_common::logging::LoggerExtensions;

use crate::database::repository::{CertificateRepository, PrunedCertificatesSummary};
use crate::services::EpochPruningTask;

/// Tool to prune the old certificates, and their signed entities, of an aggregator database.
///
/// All the certificates of the reference epoch, and of the `retention` previous epochs, are kept.
///
/// It does not free the disk space: the database must be vacuumed afterward.
pub struct CertificatePruner {
    certificate_repository: Arc<CertificateRepository>,
    certificate_verifier: Arc<dyn CertificateVerifier>,
    retention: u64,
    logger: Logger,
}

impl CertificatePruner {
    /// [CertificatePruner] factory
    pub fn new(
        certificate_repository: Arc<CertificateRepository>,
        certificate_verifier: Arc<dyn CertificateVerifier>,
        retention: u64,
        logger: Logger,
    ) -> Self {
        Self {
            certificate_repository,
            certificate_verifier,
            retention,
            logger: logger.new_with_component_name::<Self>(),
        }
    }

    /// Epoch of the latest certificate in the database, if any.
    pub async fn latest_certificate_epoch(&self) -> StdResult<Option<Epoch>> {
        Ok(self
            .get_latest_certificate()
            .await?
            .map(|certificate| certificate.epoch))
    }

    /// Count the records that [prune][Self::prune] would remove, without removing them.
    pub async fn count_prunable(
        &self,
        reference_epoch: Epoch,
    ) -> StdResult<PrunedCertificatesSummary> {
        self.certificate_repository
            .count_prunable_certificates(reference_epoch - self.retention)
            .await
    }

    /// Prune the certificates, then verify the certificate chain from the latest certificate.
    pub async fn prune(&self, reference_epoch: Epoch) -> StdResult<PrunedCertificatesSummary> {
        info!(
            self.logger, "Pruning certificates";
            "reference_epoch" => ?reference_epoch, "retention" => self.retention
        );
        let pruned = self
            .certificate_repository
            .prune_certificates(reference_epoch - self.retention)
            .await
            .with_context(|| "Failed to prune the certificates")?;

        info!(self.logger, "Certificates pruned, verifying the certificate chain"; "pruned" => ?pruned);
        if let Some(latest_certificate) = self.get_latest_certificate().await? {
            self.certificate_verifier
                .verify_certificate_chain(latest_certificate)
                .await
                .with_context(|| {
                    "The certificate chain is invalid after pruning, restore the database from its backup"
                })?;
        }

        Ok(pruned)
    }

    async fn get_latest_certificate(&self) -> StdResult<Option<Certificate>> {
        Ok(self.certificate_repository.get_latest_certificates(1).await?.pop())
    }
}

#[async_trait]
impl EpochPruningTask for CertificatePruner {
    fn pruned_data(&self) -> &'static str {
        "Certificate"
    }

    async fn prune(&self, current_epoch: Epoch) -> StdResult<()> {
        CertificatePruner::prune(self, current_epoch).await?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use crate::database::record::CertificateRecord;
    use crate::database::test_helper::{insert_certificate_records, main_db_connection};
    use crate::test::TestLogger;
    use crate::test::double::mocks::MockCertificateVerifier;

    use super::*;

    /// Each epoch has two certificates: a master, and a prunable one.
    fn repository_with_one_prunable_certificate_per_epoch(
        epochs: &[u64],
    ) -> Arc<CertificateRepository> {
        let connection = main_db_connection().unwrap();
        for epoch in epochs {
            let master_id = format!("master-{epoch}");
            insert_certificate_records(
                &connection,
                vec![
                    CertificateRecord::dummy_db_snapshot(&master_id, "parent", Epoch(*epoch), 1),
                    CertificateRecord::dummy_db_snapshot(
                        &format!("latest-{epoch}"),
                        &master_id,
                        Epoch(*epoch),
                        2,
                    ),
                ],
            );
        }

        Arc::new(CertificateRepository::new(Arc::new(connection)))
    }

    fn pruner(
        certificate_repository: Arc<CertificateRepository>,
        retention: u64,
        configure_verifier: impl FnOnce(&mut MockCertificateVerifier),
    ) -> CertificatePruner {
        let mut certificate_verifier = MockCertificateVerifier::new();
        configure_verifier(&mut certificate_verifier);

        CertificatePruner::new(
            certificate_repository,
            Arc::new(certificate_verifier),
            retention,
            TestLogger::stdout(),
        )
    }

    fn pruned(certificates: u64) -> PrunedCertificatesSummary {
        PrunedCertificatesSummary {
            certificates,
            signed_entities: 0,
        }
    }

    #[tokio::test]
    async fn get_the_epoch_of_the_latest_certificate() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[1, 2, 3]);
        let pruner = pruner(repository, 3, |_| {});

        assert_eq!(
            Some(Epoch(3)),
            pruner.latest_certificate_epoch().await.unwrap()
        );
    }

    #[tokio::test]
    async fn prune_below_the_retention_then_verify_the_chain_from_the_latest_certificate() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[1, 2, 3, 4, 5, 6]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier
                .expect_verify_certificate_chain()
                .withf(|certificate| certificate.hash == "latest-6")
                .once()
                .returning(|_| Ok(()));
        });

        // Epochs 4 to 7 are kept, even if there is no certificate for the epoch 7 yet
        assert_eq!(pruned(3), pruner.prune(Epoch(7)).await.unwrap());
        assert_eq!(pruned(0), pruner.count_prunable(Epoch(7)).await.unwrap());
    }

    #[tokio::test]
    async fn as_an_epoch_pruning_task_prune_below_the_retention_of_the_given_epoch() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[1, 2, 3, 4, 5, 6]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier
                .expect_verify_certificate_chain()
                .once()
                .returning(|_| Ok(()));
        });

        assert_eq!(pruned(3), pruner.count_prunable(Epoch(7)).await.unwrap());

        EpochPruningTask::prune(&pruner, Epoch(7)).await.unwrap();

        assert_eq!(pruned(0), pruner.count_prunable(Epoch(7)).await.unwrap());
        assert_eq!(pruned(1), pruner.count_prunable(Epoch(8)).await.unwrap());
    }

    #[tokio::test]
    async fn count_prunable_does_not_prune_nor_verify_the_chain() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[1, 2, 3, 4, 5, 6]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier.expect_verify_certificate_chain().never();
        });

        assert_eq!(pruned(2), pruner.count_prunable(Epoch(6)).await.unwrap());
        assert_eq!(pruned(2), pruner.count_prunable(Epoch(6)).await.unwrap());
    }

    #[tokio::test]
    async fn prune_fails_if_the_chain_is_invalid() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[1]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier
                .expect_verify_certificate_chain()
                .returning(|_| Err(anyhow!("invalid chain")));
        });

        let error = pruner.prune(Epoch(1)).await.unwrap_err();

        assert!(
            error.to_string().contains("restore the database from its backup"),
            "unexpected error: {error:?}"
        );
    }

    #[tokio::test]
    async fn without_certificate_nothing_is_pruned_nor_verified() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier.expect_verify_certificate_chain().never();
        });

        assert_eq!(None, pruner.latest_certificate_epoch().await.unwrap());
        assert_eq!(pruned(0), pruner.prune(Epoch(10)).await.unwrap());
    }

    mod with_a_real_certificate_chain {
        use mithril_common::certificate_chain::MithrilCertificateVerifier;
        use mithril_common::entities::SignedEntityTypeDiscriminants::{
            CardanoDatabase, CardanoTransactions, MithrilStakeDistribution,
        };
        use mithril_common::entities::{
            BlockNumber, CertificateSignature, SignedEntityType, SignedEntityTypeDiscriminants,
        };
        use mithril_common::test::builder::CertificateChainBuilder;
        use mithril_common::test::double::FakeCircuitVerificationKeyCertifier;
        use mithril_persistence::sqlite::{ConnectionExtensions, SqliteConnection};

        use crate::database::query::GetCertificateRecordQuery;
        use crate::database::test_helper::main_db_connection_with_foreign_keys;

        use super::*;

        const CERTIFICATES_PER_EPOCH: usize = 4;

        /// Build a chain with a genesis certificate in the epoch 1, then 4 certificates in each
        /// epoch from 2 to 6, and only one in the epoch 7.
        ///
        /// In each epoch the certificates are: a `CardanoDatabase` master, a `CardanoDatabase`, then
        /// two `CardanoTransactions`.
        ///
        /// Building a chain is slow, so it is kept as small as possible.
        fn pruner_with_chain() -> (CertificatePruner, Arc<SqliteConnection>) {
            let fixture = CertificateChainBuilder::new()
                .with_total_certificates(22)
                .with_certificates_per_epoch(CERTIFICATES_PER_EPOCH as u64)
                .with_total_signers_per_epoch_processor(&|_| 1)
                .with_standard_certificate_processor(&|mut certificate, context| {
                    let position_in_epoch =
                        (context.index_certificate - 1) % CERTIFICATES_PER_EPOCH;
                    if position_in_epoch >= 2 {
                        let CertificateSignature::MultiSignature(_, signature) =
                            certificate.signature
                        else {
                            panic!("a standard certificate must have a multi-signature");
                        };
                        let signed_entity_type = SignedEntityType::CardanoTransactions(
                            context.epoch,
                            BlockNumber(context.index_certificate as u64),
                        );
                        certificate.signature =
                            CertificateSignature::MultiSignature(signed_entity_type, signature);
                    }
                    certificate
                })
                .build();

            let connection = main_db_connection_with_foreign_keys().unwrap();
            insert_certificate_records(
                &connection,
                fixture
                    .reversed_chain()
                    .into_iter()
                    .map(|certificate| CertificateRecord::try_from(certificate).unwrap())
                    .collect(),
            );
            let connection = Arc::new(connection);
            let repository = Arc::new(CertificateRepository::new(connection.clone()));
            let certificate_verifier = Arc::new(MithrilCertificateVerifier::new(
                TestLogger::stdout(),
                repository.clone(),
                Arc::new(fixture.genesis_verifier.clone()),
                #[cfg(feature = "snark")]
                Arc::new(FakeCircuitVerificationKeyCertifier::that_fails()),
            ));
            let pruner = CertificatePruner::new(
                repository.clone(),
                certificate_verifier,
                3,
                TestLogger::stdout(),
            );

            (pruner, connection)
        }

        fn certificate_records(connection: &SqliteConnection) -> Vec<CertificateRecord> {
            let mut records: Vec<CertificateRecord> =
                connection.fetch(GetCertificateRecordQuery::all()).unwrap().collect();
            records.reverse();
            records
        }

        #[tokio::test]
        async fn prune_a_chain_chained_to_the_master_certificates() {
            let (pruner, connection) = pruner_with_chain();

            // Epochs 4 to 7 are kept, in the epochs 2 and 3 only the first certificate of each type
            assert_eq!(pruned(4), pruner.prune(Epoch(7)).await.unwrap());

            let records = certificate_records(&connection);
            let remaining: Vec<(u64, SignedEntityTypeDiscriminants)> = records
                .iter()
                .map(|record| (*record.epoch, record.signed_entity_type.clone().into()))
                .collect();
            assert_eq!(
                vec![
                    (1, MithrilStakeDistribution), // genesis
                    (2, CardanoDatabase),
                    (2, CardanoTransactions),
                    (3, CardanoDatabase),
                    (3, CardanoTransactions),
                    (4, CardanoDatabase),
                    (4, CardanoDatabase),
                    (4, CardanoTransactions),
                    (4, CardanoTransactions),
                    (5, CardanoDatabase),
                    (5, CardanoDatabase),
                    (5, CardanoTransactions),
                    (5, CardanoTransactions),
                    (6, CardanoDatabase),
                    (6, CardanoDatabase),
                    (6, CardanoTransactions),
                    (6, CardanoTransactions),
                    (7, CardanoDatabase),
                ],
                remaining
            );
            let orphans: Vec<&String> = records
                .iter()
                .filter_map(|record| record.parent_certificate_id.as_ref())
                .filter(|parent_id| !records.iter().any(|r| &&r.certificate_id == parent_id))
                .collect();
            assert!(orphans.is_empty(), "missing parents: {orphans:?}");
        }
    }
}
