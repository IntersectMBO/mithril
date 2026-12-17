use std::sync::Arc;

use anyhow::Context;
use slog::{Logger, info};

use mithril_common::StdResult;
use mithril_common::certificate_chain::CertificateVerifier;
use mithril_common::entities::{Certificate, Epoch};
use mithril_common::logging::LoggerExtensions;

use crate::database::repository::{CertificateRepository, PrunedCertificatesSummary};

/// Report of the certificates pruned, or that would be pruned, by the [CertificatePruner]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CertificatePruningReport {
    /// Epoch of the latest certificate, from which the retention is computed
    pub reference_epoch: Epoch,
    /// Number of records pruned
    pub pruned: PrunedCertificatesSummary,
}

/// Tool to prune the old certificates, and their signed entities, of an aggregator database.
///
/// All the certificates of the epoch of the latest certificate, and of the `retention` previous
/// epochs, are kept.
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

    /// Count the records that [prune][Self::prune] would remove, without removing them.
    ///
    /// Return `None` if there is no certificate in the database.
    pub async fn count_prunable(&self) -> StdResult<Option<CertificatePruningReport>> {
        let Some(latest_certificate) = self.get_latest_certificate().await? else {
            return Ok(None);
        };
        let reference_epoch = latest_certificate.epoch;
        let pruned = self
            .certificate_repository
            .count_prunable_certificates(reference_epoch - self.retention)
            .await?;

        Ok(Some(CertificatePruningReport {
            reference_epoch,
            pruned,
        }))
    }

    /// Prune the certificates, then verify the certificate chain from the latest certificate.
    ///
    /// Return `None` if there is no certificate in the database.
    pub async fn prune(&self) -> StdResult<Option<CertificatePruningReport>> {
        let Some(latest_certificate) = self.get_latest_certificate().await? else {
            return Ok(None);
        };
        let reference_epoch = latest_certificate.epoch;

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
        self.certificate_verifier
            .verify_certificate_chain(latest_certificate)
            .await
            .with_context(|| {
                "The certificate chain is invalid after pruning, restore the database from its backup"
            })?;

        Ok(Some(CertificatePruningReport {
            reference_epoch,
            pruned,
        }))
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

    fn report(reference_epoch: u64, certificates: u64) -> Option<CertificatePruningReport> {
        Some(CertificatePruningReport {
            reference_epoch: Epoch(reference_epoch),
            pruned: PrunedCertificatesSummary {
                certificates,
                signed_entities: 0,
            },
        })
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

        // Epochs 3 to 6 are kept
        assert_eq!(report(6, 2), pruner.prune().await.unwrap());
        assert_eq!(report(6, 0), pruner.count_prunable().await.unwrap());
    }

    #[tokio::test]
    async fn count_prunable_does_not_prune_nor_verify_the_chain() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[1, 2, 3, 4, 5, 6]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier.expect_verify_certificate_chain().never();
        });

        assert_eq!(report(6, 2), pruner.count_prunable().await.unwrap());
        assert_eq!(report(6, 2), pruner.count_prunable().await.unwrap());
    }

    #[tokio::test]
    async fn prune_fails_if_the_chain_is_invalid() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[1]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier
                .expect_verify_certificate_chain()
                .returning(|_| Err(anyhow!("invalid chain")));
        });

        let error = pruner.prune().await.unwrap_err();

        assert!(
            error.to_string().contains("restore the database from its backup"),
            "unexpected error: {error:?}"
        );
    }

    #[tokio::test]
    async fn without_certificate_there_is_no_report() {
        let repository = repository_with_one_prunable_certificate_per_epoch(&[]);
        let pruner = pruner(repository, 3, |verifier| {
            verifier.expect_verify_certificate_chain().never();
        });

        assert_eq!(None, pruner.count_prunable().await.unwrap());
        assert_eq!(None, pruner.prune().await.unwrap());
    }
}
