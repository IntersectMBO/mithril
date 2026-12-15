use std::sync::Arc;
use thiserror::Error;

use mithril_common::entities::EpochSpecifier;

use crate::{
    CardanoDatabaseSnapshot, CardanoDatabaseSnapshotListItem, MithrilResult,
    cardano_database_client::CardanoDatabaseAggregatorRequest, common::Epoch,
};

/// Error raised when the Cardano database snapshot fetched by hash is not the one requested.
#[derive(Error, Debug, PartialEq, Eq)]
pub enum CardanoDatabaseSnapshotHashError {
    /// The requested hash is not a hexadecimal string of at most 64 characters.
    #[error("The requested Cardano database snapshot hash is not a valid hexadecimal hash")]
    InvalidHash,

    /// The aggregator returned another snapshot than the one requested.
    #[error("The aggregator did not return the requested Cardano database snapshot '{requested}'")]
    HashMismatch {
        /// Hash of the requested snapshot.
        requested: String,
    },
}

/// Maximum length of the hexadecimal hash of a Cardano database snapshot.
const MAXIMUM_SNAPSHOT_HASH_LENGTH: usize = 64;

pub struct InternalArtifactRetriever {
    pub(super) aggregator_requester: Arc<dyn CardanoDatabaseAggregatorRequest>,
}

impl InternalArtifactRetriever {
    /// Constructs a new `InternalArtifactRetriever`
    pub fn new(aggregator_requester: Arc<dyn CardanoDatabaseAggregatorRequest>) -> Self {
        Self {
            aggregator_requester,
        }
    }

    /// Fetch a list of signed CardanoDatabase
    pub async fn list(&self) -> MithrilResult<Vec<CardanoDatabaseSnapshotListItem>> {
        self.aggregator_requester.list_latest().await
    }

    /// Fetch a list of signed CardanoDatabase for a given epoch
    pub async fn list_by_epoch(
        &self,
        epoch: Epoch,
    ) -> MithrilResult<Vec<CardanoDatabaseSnapshotListItem>> {
        self.aggregator_requester
            .list_by_epoch(EpochSpecifier::Number(epoch))
            .await
    }

    /// Fetch a list of signed CardanoDatabase for the latest epoch
    pub async fn list_for_latest_epoch(
        &self,
    ) -> MithrilResult<Vec<CardanoDatabaseSnapshotListItem>> {
        self.aggregator_requester.list_by_epoch(EpochSpecifier::Latest).await
    }

    /// Fetch a list of signed CardanoDatabase for the latest epoch minus the given offset
    pub async fn list_for_latest_epoch_with_offset(
        &self,
        offset: u64,
    ) -> MithrilResult<Vec<CardanoDatabaseSnapshotListItem>> {
        self.aggregator_requester
            .list_by_epoch(EpochSpecifier::LatestMinusOffset(offset))
            .await
    }

    /// Get the given Cardano database data by hash.
    pub async fn get(&self, hash: &str) -> MithrilResult<Option<CardanoDatabaseSnapshot>> {
        Self::check_hash_is_valid(hash)?;
        let cardano_database_snapshot = self.aggregator_requester.get_by_hash(hash).await?;
        if let Some(snapshot) = &cardano_database_snapshot
            && snapshot.hash != hash
        {
            return Err(CardanoDatabaseSnapshotHashError::HashMismatch {
                requested: hash.to_string(),
            }
            .into());
        }

        Ok(cardano_database_snapshot)
    }

    fn check_hash_is_valid(hash: &str) -> Result<(), CardanoDatabaseSnapshotHashError> {
        let is_valid_hash = !hash.is_empty()
            && hash.len() <= MAXIMUM_SNAPSHOT_HASH_LENGTH
            && hash.chars().all(|character| character.is_ascii_hexdigit());
        if !is_valid_hash {
            return Err(CardanoDatabaseSnapshotHashError::InvalidHash);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use anyhow::anyhow;
    use chrono::{DateTime, Utc};
    use mockall::predicate::eq;

    use mithril_common::entities::{CardanoDbBeacon, Epoch};

    use crate::cardano_database_client::{
        CardanoDatabaseClient, CardanoDatabaseClientDependencyInjector,
    };
    use crate::common::test::Dummy;

    use super::*;

    fn fake_messages() -> Vec<CardanoDatabaseSnapshotListItem> {
        vec![
            CardanoDatabaseSnapshotListItem {
                hash: "hash-123".to_string(),
                merkle_root: "mkroot-123".to_string(),
                beacon: CardanoDbBeacon {
                    epoch: Epoch(1),
                    immutable_file_number: 123,
                },
                certificate_hash: "cert-hash-123".to_string(),
                total_db_size_uncompressed: 800796318,
                created_at: DateTime::parse_from_rfc3339("2025-01-19T13:43:05.618857482Z")
                    .unwrap()
                    .with_timezone(&Utc),
                cardano_node_version: "0.0.1".to_string(),
            },
            CardanoDatabaseSnapshotListItem {
                hash: "hash-456".to_string(),
                merkle_root: "mkroot-456".to_string(),
                beacon: CardanoDbBeacon {
                    epoch: Epoch(2),
                    immutable_file_number: 456,
                },
                certificate_hash: "cert-hash-456".to_string(),
                total_db_size_uncompressed: 2960713808,
                created_at: DateTime::parse_from_rfc3339("2025-01-27T15:22:05.618857482Z")
                    .unwrap()
                    .with_timezone(&Utc),
                cardano_node_version: "0.0.1".to_string(),
            },
        ]
    }

    mod list {

        use super::*;

        #[tokio::test]
        async fn list_cardano_database_snapshots_returns_messages() {
            let message = fake_messages();
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester.expect_list_latest().return_once(move || Ok(message));
                })
                .build_cardano_database_client();

            let messages = client.list().await.unwrap();

            assert_eq!(2, messages.len());
            assert_eq!("hash-123".to_string(), messages[0].hash);
            assert_eq!("hash-456".to_string(), messages[1].hash);
        }

        #[tokio::test]
        async fn list_cardano_database_snapshots_by_epoch_returns_messages() {
            let message = fake_messages();
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester
                        .expect_list_by_epoch()
                        .with(eq(EpochSpecifier::Number(Epoch(4))))
                        .return_once(move |_| Ok(message));
                })
                .build_cardano_database_client();

            let messages = client.list_by_epoch(Epoch(4)).await.unwrap();

            assert_eq!(2, messages.len());
            assert_eq!("hash-123".to_string(), messages[0].hash);
            assert_eq!("hash-456".to_string(), messages[1].hash);
        }

        #[tokio::test]
        async fn list_cardano_database_snapshots_for_latest_epoch_returns_messages() {
            let message = fake_messages();
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester
                        .expect_list_by_epoch()
                        .with(eq(EpochSpecifier::Latest))
                        .return_once(move |_| Ok(message));
                })
                .build_cardano_database_client();

            let messages = client.list_for_latest_epoch().await.unwrap();

            assert_eq!(2, messages.len());
            assert_eq!("hash-123".to_string(), messages[0].hash);
            assert_eq!("hash-456".to_string(), messages[1].hash);
        }

        #[tokio::test]
        async fn list_cardano_database_snapshots_for_latest_epoch_with_offset_returns_messages() {
            let message = fake_messages();
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester
                        .expect_list_by_epoch()
                        .with(eq(EpochSpecifier::LatestMinusOffset(42)))
                        .return_once(move |_| Ok(message));
                })
                .build_cardano_database_client();

            let messages = client.list_for_latest_epoch_with_offset(42).await.unwrap();

            assert_eq!(2, messages.len());
            assert_eq!("hash-123".to_string(), messages[0].hash);
            assert_eq!("hash-456".to_string(), messages[1].hash);
        }
    }

    mod get {
        use super::*;

        const SNAPSHOT_HASH: &str =
            "5f2a9c0b7d3e4f1a8b6c5d4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a";

        fn snapshot_with_hash(hash: &str) -> CardanoDatabaseSnapshot {
            CardanoDatabaseSnapshot {
                hash: hash.to_string(),
                ..CardanoDatabaseSnapshot::dummy()
            }
        }

        fn client_never_requesting_the_aggregator() -> CardanoDatabaseClient {
            CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester.expect_get_by_hash().never();
                })
                .build_cardano_database_client()
        }

        #[tokio::test]
        async fn get_cardano_database_snapshot_returns_message() {
            let expected_cardano_database_snapshot = snapshot_with_hash(SNAPSHOT_HASH);
            let message = expected_cardano_database_snapshot.clone();
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester
                        .expect_get_by_hash()
                        .with(eq(SNAPSHOT_HASH.to_string()))
                        .return_once(move |_| Ok(Some(message)));
                })
                .build_cardano_database_client();

            let cardano_database = client
                .get(SNAPSHOT_HASH)
                .await
                .unwrap()
                .expect("should return a Cardano database");

            assert_eq!(expected_cardano_database_snapshot, cardano_database);
        }

        #[tokio::test]
        async fn get_cardano_database_snapshot_returns_none_when_the_snapshot_is_unknown() {
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester.expect_get_by_hash().return_once(move |_| Ok(None));
                })
                .build_cardano_database_client();

            let cardano_database = client.get(SNAPSHOT_HASH).await.unwrap();

            assert_eq!(None, cardano_database);
        }

        #[tokio::test]
        async fn get_cardano_database_snapshot_returns_error() {
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester
                        .expect_get_by_hash()
                        .return_once(move |_| Err(anyhow!("error")));
                })
                .build_cardano_database_client();

            client
                .get(SNAPSHOT_HASH)
                .await
                .expect_err("Get Cardano database should return an error");
        }

        #[tokio::test]
        async fn get_cardano_database_snapshot_rejects_another_snapshot_than_the_one_requested() {
            let other_snapshot = snapshot_with_hash(&SNAPSHOT_HASH.replace('5', "6"));
            let client = CardanoDatabaseClientDependencyInjector::new()
                .with_aggregator_requester_mock_config(|requester| {
                    requester
                        .expect_get_by_hash()
                        .return_once(move |_| Ok(Some(other_snapshot)));
                })
                .build_cardano_database_client();

            let error = client
                .get(SNAPSHOT_HASH)
                .await
                .expect_err("another snapshot than the one requested must be rejected");

            assert_eq!(
                error.downcast_ref::<CardanoDatabaseSnapshotHashError>(),
                Some(&CardanoDatabaseSnapshotHashError::HashMismatch {
                    requested: SNAPSHOT_HASH.to_string()
                })
            );
        }

        #[tokio::test]
        async fn get_cardano_database_snapshot_rejects_a_hash_that_is_not_hexadecimal_before_requesting_it()
         {
            let error = client_never_requesting_the_aggregator()
                .get("\u{1b}[31m5f2a9c0b")
                .await
                .expect_err("a hash that is not hexadecimal must be rejected");

            assert_eq!(
                error.downcast_ref::<CardanoDatabaseSnapshotHashError>(),
                Some(&CardanoDatabaseSnapshotHashError::InvalidHash)
            );
        }

        #[tokio::test]
        async fn get_cardano_database_snapshot_rejects_an_empty_hash_before_requesting_it() {
            let error = client_never_requesting_the_aggregator()
                .get("")
                .await
                .expect_err("an empty hash must be rejected");

            assert_eq!(
                error.downcast_ref::<CardanoDatabaseSnapshotHashError>(),
                Some(&CardanoDatabaseSnapshotHashError::InvalidHash)
            );
        }

        #[tokio::test]
        async fn get_cardano_database_snapshot_rejects_a_hash_longer_than_the_maximum_length_before_requesting_it()
         {
            let too_long_hash = "a".repeat(MAXIMUM_SNAPSHOT_HASH_LENGTH + 1);

            let error = client_never_requesting_the_aggregator()
                .get(&too_long_hash)
                .await
                .expect_err("a hash longer than the maximum length must be rejected");

            assert_eq!(
                error.downcast_ref::<CardanoDatabaseSnapshotHashError>(),
                Some(&CardanoDatabaseSnapshotHashError::InvalidHash)
            );
        }
    }
}
