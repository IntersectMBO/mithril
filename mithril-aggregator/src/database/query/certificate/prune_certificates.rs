use sqlite::Value;

use mithril_common::StdResult;
use mithril_common::entities::{Epoch, SignedEntityTypeDiscriminants};
use mithril_persistence::sqlite::{Query, WhereCondition};

/// Query to prune the old certificates, or their signed entities, from the sqlite database
///
/// The following certificates are never pruned:
/// - genesis certificates
/// - master certificates, i.e. those whose parent is in another epoch (see [MasterCertificateQuery][super::MasterCertificateQuery])
/// - certificates of a [protected signed entity type][Self::PROTECTED_SIGNED_ENTITY_TYPES]
/// - the first certificate of each signed entity type in each epoch
///
/// The signed entities must be pruned before the certificates since they reference them.
///
/// Contrary to the other delete queries, it does not return the deleted records: SQLite would hold
/// them all in memory, which can amount to several gigabytes of certificates.
pub struct PruneCertificatesQuery {
    table: &'static str,
    condition: WhereCondition,
}

impl PruneCertificatesQuery {
    const PROTECTED_SIGNED_ENTITY_TYPES: [SignedEntityTypeDiscriminants; 2] = [
        SignedEntityTypeDiscriminants::MithrilStakeDistribution,
        SignedEntityTypeDiscriminants::CardanoStakeDistribution,
    ];

    pub fn certificates_below_epoch_threshold(epoch_threshold: Epoch) -> StdResult<Self> {
        Self::new("certificate", epoch_threshold)
    }

    pub fn signed_entities_below_epoch_threshold(epoch_threshold: Epoch) -> StdResult<Self> {
        Self::new("signed_entity", epoch_threshold)
    }

    fn new(table: &'static str, epoch_threshold: Epoch) -> StdResult<Self> {
        let epoch_threshold = Value::Integer(epoch_threshold.try_into()?);
        let [protected_type_1, protected_type_2] = Self::PROTECTED_SIGNED_ENTITY_TYPES
            .map(|signed_entity_type| Value::Integer(signed_entity_type.index() as i64));
        // The inner join on the parent excludes the genesis certificates
        let condition = WhereCondition::new(
            r#"certificate_id in (
    select c.certificate_id
    from certificate as c
        join certificate as parent on parent.certificate_id = c.parent_certificate_id
    where c.epoch < ?*
        and c.epoch = parent.epoch
        and c.signed_entity_type_id not in (?*, ?*)
        and c.ROWID not in (
            select min(ROWID) from certificate where epoch < ?* group by epoch, signed_entity_type_id
        )
)"#,
            vec![
                epoch_threshold.clone(),
                protected_type_1,
                protected_type_2,
                epoch_threshold,
            ],
        );

        Ok(Self { table, condition })
    }

    /// Name of the table pruned by this query
    pub fn table(&self) -> &'static str {
        self.table
    }
}

impl Query for PruneCertificatesQuery {
    type Entity = ();

    fn filters(&self) -> WhereCondition {
        self.condition.clone()
    }

    fn get_definition(&self, condition: &str) -> String {
        format!("delete from {} where {condition}", self.table)
    }
}

#[cfg(test)]
mod tests {
    use mithril_common::entities::{BlockNumber, BlockNumberOffset, SignedEntityType};
    use mithril_persistence::sqlite::{ConnectionExtensions, SqliteConnection};

    use crate::database::query::{GetCertificateRecordQuery, GetSignedEntityRecordQuery};
    use crate::database::record::{CertificateRecord, SignedEntityRecord};
    use crate::database::test_helper::{
        insert_certificate_records, insert_signed_entities, main_db_connection_with_foreign_keys,
    };

    use super::*;

    fn connection_with(certificates: Vec<CertificateRecord>) -> SqliteConnection {
        let connection = main_db_connection_with_foreign_keys().unwrap();
        insert_certificate_records(&connection, certificates);
        connection
    }

    fn cardano_block_tx(id: &str, parent_id: &str, epoch: Epoch, block: u64) -> CertificateRecord {
        let signed_entity_type = SignedEntityType::CardanoBlocksTransactions(
            epoch,
            BlockNumber(block),
            BlockNumberOffset(0),
        );
        CertificateRecord::dummy(id, parent_id, epoch, signed_entity_type)
    }

    fn remaining_certificates(connection: &SqliteConnection) -> Vec<String> {
        let mut ids: Vec<String> = connection
            .fetch(GetCertificateRecordQuery::all())
            .unwrap()
            .map(|c| c.certificate_id)
            .collect();
        ids.reverse();
        ids
    }

    #[test]
    fn prune_only_non_first_certificates_of_each_type_below_threshold() {
        let connection = connection_with(vec![
            CertificateRecord::dummy_genesis("genesis", Epoch(1)),
            CertificateRecord::dummy_db_snapshot("db-1-first", "genesis", Epoch(1), 10),
            cardano_block_tx("tx-1-first", "genesis", Epoch(1), 100),
            CertificateRecord::dummy_db_snapshot("db-1-pruned", "genesis", Epoch(1), 11),
            cardano_block_tx("tx-1-pruned", "genesis", Epoch(1), 101),
            cardano_block_tx("tx-2-master", "genesis", Epoch(2), 200),
            cardano_block_tx("tx-2-above-threshold", "tx-2-master", Epoch(2), 201),
        ]);

        connection
            .apply(PruneCertificatesQuery::certificates_below_epoch_threshold(Epoch(2)).unwrap())
            .unwrap();

        assert_eq!(
            vec![
                "genesis",
                "db-1-first",
                "tx-1-first",
                "tx-2-master",
                "tx-2-above-threshold",
            ],
            remaining_certificates(&connection)
        );
    }

    #[test]
    fn prune_keeps_all_genesis_and_master_certificates() {
        let connection = connection_with(vec![
            CertificateRecord::dummy_genesis("genesis-1", Epoch(1)),
            cardano_block_tx("tx-2-master-1", "genesis-1", Epoch(2), 200),
            cardano_block_tx("tx-2-master-2", "genesis-1", Epoch(2), 201),
            cardano_block_tx("tx-2-pruned-1", "tx-2-master-1", Epoch(2), 202),
            cardano_block_tx("tx-2-pruned-2", "tx-2-master-2", Epoch(2), 203),
            CertificateRecord::dummy_genesis("genesis-2", Epoch(2)),
        ]);

        connection
            .apply(PruneCertificatesQuery::certificates_below_epoch_threshold(Epoch(10)).unwrap())
            .unwrap();

        assert_eq!(
            vec!["genesis-1", "tx-2-master-1", "tx-2-master-2", "genesis-2"],
            remaining_certificates(&connection)
        );
    }

    #[test]
    fn prune_keeps_all_certificates_of_protected_signed_entity_types() {
        let msd = SignedEntityType::MithrilStakeDistribution(Epoch(1));
        let csd = SignedEntityType::CardanoStakeDistribution(Epoch(1));
        let connection = connection_with(vec![
            CertificateRecord::dummy_genesis("genesis", Epoch(1)),
            CertificateRecord::dummy("msd-1", "genesis", Epoch(1), msd.clone()),
            CertificateRecord::dummy("msd-2", "genesis", Epoch(1), msd),
            CertificateRecord::dummy("csd-1", "genesis", Epoch(1), csd.clone()),
            CertificateRecord::dummy("csd-2", "genesis", Epoch(1), csd),
        ]);

        connection
            .apply(PruneCertificatesQuery::certificates_below_epoch_threshold(Epoch(10)).unwrap())
            .unwrap();

        assert_eq!(
            vec!["genesis", "msd-1", "msd-2", "csd-1", "csd-2"],
            remaining_certificates(&connection)
        );
    }

    #[test]
    fn prune_signed_entities_only_removes_those_of_prunable_certificates() {
        let certificates = vec![
            cardano_block_tx("tx-first", "genesis", Epoch(1), 100),
            cardano_block_tx("tx-pruned", "genesis", Epoch(1), 101),
        ];
        let connection =
            connection_with(vec![CertificateRecord::dummy_genesis("genesis", Epoch(1))]);
        insert_certificate_records(&connection, certificates.clone());
        insert_signed_entities(
            &connection,
            certificates
                .iter()
                .map(SignedEntityRecord::dummy_for_certificate)
                .collect(),
        )
        .unwrap();

        connection
            .apply(PruneCertificatesQuery::signed_entities_below_epoch_threshold(Epoch(2)).unwrap())
            .unwrap();

        let remaining_signed_entities: Vec<String> = connection
            .fetch(GetSignedEntityRecordQuery::all())
            .unwrap()
            .map(|s| s.certificate_id)
            .collect();
        assert_eq!(vec!["tx-first"], remaining_signed_entities);
        assert_eq!(
            vec!["genesis", "tx-first", "tx-pruned"],
            remaining_certificates(&connection)
        );
    }
}
