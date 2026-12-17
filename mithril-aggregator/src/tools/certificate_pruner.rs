use std::sync::Arc;

use anyhow::Context;
use slog::{Logger, info};

use mithril_common::StdResult;
use mithril_common::certificate_chain::CertificateVerifier;
use mithril_common::entities::{Certificate, Epoch};
use mithril_common::logging::LoggerExtensions;

use crate::database::repository::{CertificateRepository, PrunedCertificatesSummary};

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
}
