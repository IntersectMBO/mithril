use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use mithril_common::StdError;
use mithril_common::crypto_helper::ProtocolParameters;
use mithril_common::entities::{
    BlockNumber, CardanoDatabaseSnapshot, Epoch, SignedEntityType, Snapshot, StakeDistribution,
};
#[cfg(test)]
use mithril_common::entities::{CardanoStakeDistribution, MithrilStakeDistribution};
use mithril_common::messages::{
    CardanoBlocksTransactionsSnapshotListItemMessage, CardanoBlocksTransactionsSnapshotMessage,
    CardanoDatabaseSnapshotListItemMessage, CardanoDatabaseSnapshotMessage,
    CardanoStakeDistributionListItemMessage, CardanoStakeDistributionMessage,
    CardanoTransactionSnapshotListItemMessage, CardanoTransactionSnapshotMessage,
    MithrilStakeDistributionListItemMessage, MithrilStakeDistributionMessage,
    SignerWithStakeMessagePart,
};
use mithril_common::signable_builder::{Artifact, SignedEntity};
use mithril_persistence::database::Hydrator;
use mithril_persistence::sqlite::{HydrationError, Projection, SqLiteEntity};

/// SignedEntity record is the representation of a stored signed_entity.
#[derive(Debug, PartialEq, Clone)]
pub struct SignedEntityRecord {
    /// Signed entity id.
    pub signed_entity_id: String,

    /// Signed entity type.
    pub signed_entity_type: SignedEntityType,

    /// Certificate id for this signed entity.
    pub certificate_id: String,

    /// Raw artifact (in JSON format).
    pub artifact: String,

    /// Date and time when the signed_entity was created
    pub created_at: DateTime<Utc>,
}

#[cfg(test)]
impl From<CardanoStakeDistribution> for SignedEntityRecord {
    fn from(cardano_stake_distribution: CardanoStakeDistribution) -> Self {
        SignedEntityRecord::from_cardano_stake_distribution(cardano_stake_distribution)
    }
}

#[cfg(test)]
impl From<MithrilStakeDistribution> for SignedEntityRecord {
    fn from(mithril_stake_distribution: MithrilStakeDistribution) -> Self {
        let entity = serde_json::to_string(&mithril_stake_distribution).unwrap();

        SignedEntityRecord {
            signed_entity_id: mithril_stake_distribution.hash.clone(),
            signed_entity_type: SignedEntityType::MithrilStakeDistribution(
                mithril_stake_distribution.epoch,
            ),
            certificate_id: format!("certificate-{}", mithril_stake_distribution.hash),
            artifact: entity,
            created_at: DateTime::parse_from_rfc3339("2023-01-19T13:43:05.618857482Z")
                .unwrap()
                .with_timezone(&Utc),
        }
    }
}

#[cfg(test)]
impl From<CardanoDatabaseSnapshot> for SignedEntityRecord {
    fn from(value: CardanoDatabaseSnapshot) -> Self {
        let entity = serde_json::to_string(&value).unwrap();

        SignedEntityRecord {
            signed_entity_id: value.hash.clone(),
            signed_entity_type: SignedEntityType::CardanoDatabase(value.beacon),
            certificate_id: format!("certificate-{}", value.hash),
            artifact: entity,
            created_at: DateTime::parse_from_rfc3339("2023-01-19T13:43:05.618857482Z")
                .unwrap()
                .with_timezone(&Utc),
        }
    }
}

#[cfg(test)]
impl SignedEntityRecord {
    pub(crate) fn fake_with_signed_entity(signed_entity_type: SignedEntityType) -> Self {
        use mithril_common::test::double::fake_data;
        fn get_id_and_artifact(artifact: &(impl Artifact + serde::Serialize)) -> (String, String) {
            (artifact.get_id(), serde_json::to_string(artifact).unwrap())
        }

        let (id, artifact) = match signed_entity_type.clone() {
            SignedEntityType::MithrilStakeDistribution(epoch) => {
                let artifact = fake_data::mithril_stake_distribution(epoch, vec![]);
                get_id_and_artifact(&artifact)
            }
            SignedEntityType::CardanoStakeDistribution(epoch) => {
                let artifact = fake_data::cardano_stake_distribution(epoch);
                get_id_and_artifact(&artifact)
            }
            SignedEntityType::CardanoDatabase(cardano_db_beacon) => {
                let mut artifact =
                    fake_data::cardano_database_snapshot(cardano_db_beacon.immutable_file_number);
                artifact.beacon = cardano_db_beacon;
                get_id_and_artifact(&artifact)
            }
            SignedEntityType::CardanoTransactions(_epoch, block_number) => {
                let artifact = fake_data::cardano_transactions_snapshot(block_number);
                get_id_and_artifact(&artifact)
            }
            SignedEntityType::CardanoBlocksTransactions(
                _epoch,
                _block_number,
                _block_number_offset,
            ) => {
                let artifact = fake_data::cardano_blocks_transactions_snapshot(
                    _block_number,
                    _block_number_offset,
                );
                get_id_and_artifact(&artifact)
            }
        };

        SignedEntityRecord {
            signed_entity_id: id.clone(),
            signed_entity_type,
            certificate_id: format!("certificate-{id}"),
            artifact,
            created_at: DateTime::parse_from_rfc3339("2023-01-19T13:43:05.618857482Z")
                .unwrap()
                .with_timezone(&Utc),
        }
    }

    pub(crate) fn dummy_for_certificate(certificate: &super::CertificateRecord) -> Self {
        Self {
            signed_entity_id: format!("entity-{}", certificate.certificate_id),
            signed_entity_type: certificate.signed_entity_type.clone(),
            certificate_id: certificate.certificate_id.clone(),
            artifact: "{}".to_string(),
            created_at: certificate.sealed_at,
        }
    }

    pub(crate) fn from_cardano_stake_distribution(
        cardano_stake_distribution: CardanoStakeDistribution,
    ) -> Self {
        let entity = serde_json::to_string(&cardano_stake_distribution).unwrap();

        SignedEntityRecord {
            signed_entity_id: cardano_stake_distribution.hash.clone(),
            signed_entity_type: SignedEntityType::CardanoStakeDistribution(
                cardano_stake_distribution.epoch,
            ),
            certificate_id: format!("certificate-{}", cardano_stake_distribution.hash),
            artifact: entity,
            created_at: DateTime::parse_from_rfc3339("2023-01-19T13:43:05.618857482Z")
                .unwrap()
                .with_timezone(&Utc),
        }
    }

    pub(crate) fn fake_records(number_if_records: usize) -> Vec<SignedEntityRecord> {
        use mithril_common::test::double::fake_data;

        let snapshots = fake_data::cardano_database_snapshots(number_if_records as u64);
        (0..number_if_records)
            .map(|idx| {
                let snapshot = snapshots.get(idx).unwrap().to_owned();
                let entity = serde_json::to_string(&snapshot).unwrap();
                SignedEntityRecord {
                    signed_entity_id: snapshot.hash,
                    signed_entity_type: SignedEntityType::CardanoDatabase(snapshot.beacon),
                    certificate_id: format!("certificate-{idx}"),
                    artifact: entity,
                    created_at: DateTime::parse_from_rfc3339("2023-01-19T13:43:05.618857482Z")
                        .unwrap()
                        .with_timezone(&Utc),
                }
            })
            .collect()
    }
}

impl From<SignedEntityRecord> for Snapshot {
    fn from(other: SignedEntityRecord) -> Snapshot {
        serde_json::from_str(&other.artifact).unwrap()
    }
}

impl<T> TryFrom<SignedEntityRecord> for SignedEntity<T>
where
    for<'a> T: Artifact + Serialize + Deserialize<'a>,
{
    type Error = StdError;

    fn try_from(other: SignedEntityRecord) -> Result<SignedEntity<T>, Self::Error> {
        let signed_entity = SignedEntity {
            signed_entity_id: other.signed_entity_id,
            signed_entity_type: other.signed_entity_type,
            created_at: other.created_at,
            certificate_id: other.certificate_id,
            artifact: serde_json::from_str::<T>(&other.artifact)?,
        };

        Ok(signed_entity)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoDatabaseSnapshotMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        let artifact = serde_json::from_str::<CardanoDatabaseSnapshot>(&value.artifact)?;
        let cardano_database_snapshot_message = CardanoDatabaseSnapshotMessage {
            hash: artifact.hash,
            merkle_root: artifact.merkle_root,
            network: artifact.network.to_string(),
            beacon: artifact.beacon,
            certificate_hash: value.certificate_id,
            total_db_size_uncompressed: artifact.total_db_size_uncompressed,
            created_at: value.created_at,
            digests: artifact.digests.into(),
            immutables: artifact.immutables.into(),
            ancillary: artifact.ancillary.into(),
            cardano_node_version: artifact.cardano_node_version,
        };

        Ok(cardano_database_snapshot_message)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoDatabaseSnapshotListItemMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        let artifact = serde_json::from_str::<CardanoDatabaseSnapshot>(&value.artifact)?;
        let cardano_database_snapshot_list_item_message = CardanoDatabaseSnapshotListItemMessage {
            hash: artifact.hash,
            merkle_root: artifact.merkle_root,
            beacon: artifact.beacon,
            certificate_hash: value.certificate_id,
            total_db_size_uncompressed: artifact.total_db_size_uncompressed,
            created_at: value.created_at,
            cardano_node_version: artifact.cardano_node_version,
        };

        Ok(cardano_database_snapshot_list_item_message)
    }
}

impl TryFrom<SignedEntityRecord> for MithrilStakeDistributionMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpMithrilStakeDistribution {
            epoch: Epoch,
            signers_with_stake: Vec<SignerWithStakeMessagePart>,
            hash: String,
            protocol_parameters: ProtocolParameters,
        }
        let artifact = serde_json::from_str::<TmpMithrilStakeDistribution>(&value.artifact)?;
        let mithril_stake_distribution_message = MithrilStakeDistributionMessage {
            epoch: artifact.epoch,
            signers_with_stake: artifact.signers_with_stake,
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
            protocol_parameters: artifact.protocol_parameters.into(),
        };

        Ok(mithril_stake_distribution_message)
    }
}

impl TryFrom<SignedEntityRecord> for MithrilStakeDistributionListItemMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpMithrilStakeDistribution {
            epoch: Epoch,
            hash: String,
        }
        let artifact = serde_json::from_str::<TmpMithrilStakeDistribution>(&value.artifact)?;
        let message = MithrilStakeDistributionListItemMessage {
            epoch: artifact.epoch,
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
        };

        Ok(message)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoTransactionSnapshotMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpCardanoTransaction {
            merkle_root: String,
            block_number: BlockNumber,
            hash: String,
        }
        let artifact = serde_json::from_str::<TmpCardanoTransaction>(&value.artifact)?;
        let cardano_transaction_message = CardanoTransactionSnapshotMessage {
            merkle_root: artifact.merkle_root,
            epoch: value.signed_entity_type.get_epoch(),
            block_number: artifact.block_number,
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
        };

        Ok(cardano_transaction_message)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoTransactionSnapshotListItemMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpCardanoTransaction {
            merkle_root: String,
            block_number: BlockNumber,
            hash: String,
        }
        let artifact = serde_json::from_str::<TmpCardanoTransaction>(&value.artifact)?;
        let message = CardanoTransactionSnapshotListItemMessage {
            merkle_root: artifact.merkle_root,
            epoch: value.signed_entity_type.get_epoch(),
            block_number: artifact.block_number,
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
        };

        Ok(message)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoBlocksTransactionsSnapshotMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpCardanoBlocksTransactions {
            merkle_root: String,
            block_number_signed: BlockNumber,
            block_number_tip: BlockNumber,
            hash: String,
        }
        let artifact = serde_json::from_str::<TmpCardanoBlocksTransactions>(&value.artifact)?;
        let cardano_blocks_transactions_message = CardanoBlocksTransactionsSnapshotMessage {
            merkle_root: artifact.merkle_root,
            epoch: value.signed_entity_type.get_epoch(),
            block_number_signed: artifact.block_number_signed,
            block_number_tip: artifact.block_number_tip,
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
        };

        Ok(cardano_blocks_transactions_message)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoBlocksTransactionsSnapshotListItemMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpCardanoBlocksTransactions {
            merkle_root: String,
            block_number_signed: BlockNumber,
            block_number_tip: BlockNumber,
            hash: String,
        }
        let artifact = serde_json::from_str::<TmpCardanoBlocksTransactions>(&value.artifact)?;
        let message = CardanoBlocksTransactionsSnapshotListItemMessage {
            merkle_root: artifact.merkle_root,
            epoch: value.signed_entity_type.get_epoch(),
            block_number_signed: artifact.block_number_signed,
            block_number_tip: artifact.block_number_tip,
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
        };

        Ok(message)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoStakeDistributionMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpCardanoStakeDistribution {
            hash: String,
            stake_distribution: StakeDistribution,
        }
        let artifact = serde_json::from_str::<TmpCardanoStakeDistribution>(&value.artifact)?;
        let cardano_stake_distribution_message = CardanoStakeDistributionMessage {
            // The epoch stored in the signed entity type beacon corresponds to epoch
            // at the end of which the Cardano stake distribution is computed by the Cardano node.
            epoch: value.signed_entity_type.get_epoch(),
            stake_distribution: artifact.stake_distribution,
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
        };

        Ok(cardano_stake_distribution_message)
    }
}

impl TryFrom<SignedEntityRecord> for CardanoStakeDistributionListItemMessage {
    type Error = StdError;

    fn try_from(value: SignedEntityRecord) -> Result<Self, Self::Error> {
        #[derive(Deserialize)]
        struct TmpCardanoStakeDistribution {
            hash: String,
        }
        let artifact = serde_json::from_str::<TmpCardanoStakeDistribution>(&value.artifact)?;
        let message = CardanoStakeDistributionListItemMessage {
            // The epoch stored in the signed entity type beacon corresponds to epoch
            // at the end of which the Cardano stake distribution is computed by the Cardano node.
            epoch: value.signed_entity_type.get_epoch(),
            hash: artifact.hash,
            certificate_hash: value.certificate_id,
            created_at: value.created_at,
        };

        Ok(message)
    }
}

impl SqLiteEntity for SignedEntityRecord {
    fn hydrate(row: sqlite::Row) -> Result<Self, HydrationError>
    where
        Self: Sized,
    {
        let signed_entity_id = row.read::<&str, _>(0).to_string();
        let signed_entity_type_id_int = row.read::<i64, _>(1);
        let certificate_id = row.read::<&str, _>(2).to_string();
        let beacon_str = Hydrator::read_signed_entity_beacon_column(&row, 3);
        let artifact_str = row.read::<&str, _>(4).to_string();
        let created_at = row.read::<&str, _>(5);

        let signed_entity_record = Self {
            signed_entity_id,
            signed_entity_type: Hydrator::hydrate_signed_entity_type(
                signed_entity_type_id_int.try_into().map_err(|e| {
                    HydrationError::InvalidData(format!(
                        "Could not cast i64 ({signed_entity_type_id_int}) to u16. Error: '{e}'"
                    ))
                })?,
                &beacon_str,
            )?,
            certificate_id,
            artifact: artifact_str,
            created_at: DateTime::parse_from_rfc3339(created_at)
                .map_err(|e| {
                    HydrationError::InvalidData(format!(
                        "Could not turn string '{created_at}' to rfc3339 Datetime. Error: {e}"
                    ))
                })?
                .with_timezone(&Utc),
        };

        Ok(signed_entity_record)
    }

    fn get_projection() -> Projection {
        Projection::from(&[
            (
                "signed_entity_id",
                "{:signed_entity:}.signed_entity_id",
                "text",
            ),
            (
                "signed_entity_type_id",
                "{:signed_entity:}.signed_entity_type_id",
                "integer",
            ),
            ("certificate_id", "{:signed_entity:}.certificate_id", "text"),
            ("beacon", "{:signed_entity:}.beacon", "text"),
            ("artifact", "{:signed_entity:}.artifact", "text"),
            ("created_at", "{:signed_entity:}.created_at", "text"),
        ])
    }
}
