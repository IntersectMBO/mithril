use std::sync::Arc;

use mithril_common::StdResult;
use mithril_common::entities::Epoch;
use mithril_persistence::sqlite::{ConnectionExtensions, Query, SqliteConnection};

use crate::database::query::PruneCertificatesQuery;

/// Number of records removed, or that would be removed, by the [CertificatePruner]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrunedCertificatesSummary {
    /// Number of certificates
    pub certificates: u64,
    /// Number of signed entities linked to those certificates
    pub signed_entities: u64,
}

/// Prune the certificates older than a number of epochs, and their signed entities.
///
/// See `PruneCertificatesQuery` for the certificates that are always kept.
pub struct CertificatePruner {
    connection: Arc<SqliteConnection>,
    retention: u64,
}

impl CertificatePruner {
    /// Create a new pruner that keeps all the certificates of the current epoch and of the
    /// `retention` previous ones.
    pub fn new(connection: Arc<SqliteConnection>, retention: u64) -> Self {
        Self {
            connection,
            retention,
        }
    }

    /// Count the records that [prune][Self::prune] would remove, without removing them.
    pub fn count_prunable(&self, current_epoch: Epoch) -> StdResult<PrunedCertificatesSummary> {
        let threshold = current_epoch - self.retention;

        Ok(PrunedCertificatesSummary {
            certificates: self.count(
                PruneCertificatesQuery::certificates_below_epoch_threshold(threshold)?,
            )?,
            signed_entities: self
                .count(PruneCertificatesQuery::signed_entities_below_epoch_threshold(threshold)?)?,
        })
    }

    /// Prune the certificates and their signed entities in a single transaction.
    pub fn prune(&self, current_epoch: Epoch) -> StdResult<PrunedCertificatesSummary> {
        let threshold = current_epoch - self.retention;
        let summary = self.count_prunable(current_epoch)?;

        let transaction = self.connection.begin_transaction()?;
        self.connection
            .apply(PruneCertificatesQuery::signed_entities_below_epoch_threshold(threshold)?)?;
        self.connection
            .apply(PruneCertificatesQuery::certificates_below_epoch_threshold(
                threshold,
            )?)?;
        transaction.commit()?;

        Ok(summary)
    }

    fn count(&self, query: PruneCertificatesQuery) -> StdResult<u64> {
        let (condition, parameters) = query.filters().expand();
        let count: i64 = self.connection.query_single_cell(
            format!("select count(*) from {} where {condition}", query.table()),
            &parameters,
        )?;

        Ok(count.try_into()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::database::record::{CertificateRecord, SignedEntityRecord};
    use crate::database::test_helper::{
        insert_certificate_records, insert_signed_entities, main_db_connection_with_foreign_keys,
    };

    use super::*;

    const NOTHING_PRUNED: PrunedCertificatesSummary = PrunedCertificatesSummary {
        certificates: 0,
        signed_entities: 0,
    };

    fn empty_database() -> Arc<SqliteConnection> {
        Arc::new(main_db_connection_with_foreign_keys().unwrap())
    }

    /// Each epoch has two certificates: a master, and a prunable one (with a signed entity only for
    /// odd epochs).
    fn database_with_one_prunable_certificate_per_epoch(epochs: &[u64]) -> Arc<SqliteConnection> {
        let connection = empty_database();
        insert_certificate_records(
            &connection,
            vec![CertificateRecord::dummy_genesis("genesis", Epoch(0))],
        );

        for epoch in epochs {
            let master_id = format!("master-{epoch}");
            let certificate = |id: &str, parent: &str, immutable: u64| {
                CertificateRecord::dummy_db_snapshot(id, parent, Epoch(*epoch), immutable)
            };
            let kept = certificate(&master_id, "genesis", epoch * 10);
            let prunable = certificate(&format!("prunable-{epoch}"), &master_id, epoch * 10 + 1);

            let mut signed_entities = vec![SignedEntityRecord::dummy_for_certificate(&kept)];
            if epoch % 2 == 1 {
                signed_entities.push(SignedEntityRecord::dummy_for_certificate(&prunable));
            }
            insert_certificate_records(&connection, vec![kept, prunable]);
            insert_signed_entities(&connection, signed_entities).unwrap();
        }

        connection
    }

    #[test]
    fn prune_keeps_the_current_epoch_and_the_retention_previous_ones() {
        let connection = database_with_one_prunable_certificate_per_epoch(&[1, 2, 3, 4, 5, 6]);
        let pruner = CertificatePruner::new(connection, 3);

        // Epochs 3 to 6 are kept
        assert_eq!(
            PrunedCertificatesSummary {
                certificates: 2,
                signed_entities: 1,
            },
            pruner.prune(Epoch(6)).unwrap()
        );
        // Only the epoch 3 becomes prunable
        assert_eq!(
            PrunedCertificatesSummary {
                certificates: 1,
                signed_entities: 1,
            },
            pruner.prune(Epoch(7)).unwrap()
        );
    }

    #[test]
    fn count_prunable_returns_the_same_summary_as_prune_without_removing_anything() {
        let connection = database_with_one_prunable_certificate_per_epoch(&[1, 2, 3]);
        let pruner = CertificatePruner::new(connection, 3);

        let summary = pruner.count_prunable(Epoch(10)).unwrap();

        assert_eq!(
            PrunedCertificatesSummary {
                certificates: 3,
                signed_entities: 2,
            },
            summary
        );
        assert_eq!(summary, pruner.count_prunable(Epoch(10)).unwrap());
        assert_eq!(summary, pruner.prune(Epoch(10)).unwrap());
    }

    #[test]
    fn pruning_twice_removes_nothing_the_second_time() {
        let connection = database_with_one_prunable_certificate_per_epoch(&[1, 2, 3]);
        let pruner = CertificatePruner::new(connection, 3);

        assert_ne!(NOTHING_PRUNED, pruner.prune(Epoch(10)).unwrap());
        assert_eq!(NOTHING_PRUNED, pruner.prune(Epoch(10)).unwrap());
    }

    #[test]
    fn pruning_an_empty_database_does_not_fail() {
        let pruner = CertificatePruner::new(empty_database(), 3);

        assert_eq!(NOTHING_PRUNED, pruner.prune(Epoch(10)).unwrap());
    }
}
