use std::collections::BTreeSet;
use std::ops::{Deref, Range};
use std::sync::Arc;

use mithril_cardano_node_chain::chain_importer::{
    ChainDataPruner, ChainDataStore, HighestStoredBlockNumberGetter,
};
use mithril_cardano_node_chain::chain_scanner::StoredChainPointRetriever;
use mithril_common::StdResult;
use mithril_common::crypto_helper::{MKTreeNode, MKTreeStorer};
use mithril_common::entities::{
    BlockNumber, BlockRange, CardanoBlockTransactionMkTreeNode, CardanoBlockWithTransactions,
    CardanoTransaction, ChainPoint, SlotNumber,
};
use mithril_common::signable_builder::{BlockRangeRootRetriever, LegacyBlockRangeRootRetriever};
use mithril_persistence::database::repository::CardanoTransactionRepository;
use mithril_persistence::sqlite::SqliteConnectionPool;

/// Wrapper around [CardanoTransactionRepository] to allow traits implementations
pub struct SignerCardanoChainDataRepository {
    inner: CardanoTransactionRepository,
}

impl SignerCardanoChainDataRepository {
    /// Instantiate a new `SignerCardanoChainDataRepository`
    pub fn new(connection_pool: Arc<SqliteConnectionPool>) -> Self {
        Self {
            inner: CardanoTransactionRepository::new(connection_pool),
        }
    }
}

impl Deref for SignerCardanoChainDataRepository {
    type Target = CardanoTransactionRepository;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

#[async_trait::async_trait]
impl StoredChainPointRetriever for SignerCardanoChainDataRepository {
    async fn get_highest_chain_point(&self) -> StdResult<Option<ChainPoint>> {
        self.inner.get_transaction_highest_chain_point().await
    }

    async fn get_chain_points_by_block_numbers(
        &self,
        block_numbers: Vec<BlockNumber>,
    ) -> StdResult<Vec<ChainPoint>> {
        self.inner.get_chain_points_by_block_numbers(block_numbers).await
    }
}

#[async_trait::async_trait]
impl ChainDataStore for SignerCardanoChainDataRepository {
    async fn get_highest_beacon(&self) -> StdResult<Option<ChainPoint>> {
        self.inner.get_transaction_highest_chain_point().await
    }

    async fn get_highest_block_range(&self) -> StdResult<Option<BlockRange>> {
        let record = self.inner.retrieve_highest_block_range_root().await?;
        Ok(record.map(|record| record.range))
    }

    async fn get_highest_legacy_block_range(&self) -> StdResult<Option<BlockRange>> {
        self.inner.last_completed_legacy_range()
    }

    async fn mark_empty_legacy_block_range(&self, range: BlockRange) -> StdResult<()> {
        self.inner.mark_empty_legacy_block_range(range)
    }

    async fn store_blocks_and_transactions(
        &self,
        block_with_transactions: Vec<CardanoBlockWithTransactions>,
    ) -> StdResult<()> {
        self.inner
            .store_blocks_and_transactions(block_with_transactions)
            .await
    }

    async fn get_blocks_and_transactions_in_range(
        &self,
        range: Range<BlockNumber>,
    ) -> StdResult<BTreeSet<CardanoBlockTransactionMkTreeNode>> {
        let records = self.inner.get_blocks_with_transactions_in_range_blocks(range).await?;
        Ok(records.into_iter().flat_map(|b| b.into_mk_tree_nodes()).collect())
    }

    async fn get_transactions_in_range(
        &self,
        range: Range<BlockNumber>,
    ) -> StdResult<Vec<CardanoTransaction>> {
        self.get_transactions_in_range_blocks(range).await.map(|v| {
            v.into_iter()
                .map(|record| record.into())
                .collect::<Vec<CardanoTransaction>>()
        })
    }

    async fn store_block_range_roots(
        &self,
        block_ranges: Vec<(BlockRange, MKTreeNode)>,
    ) -> StdResult<()> {
        if !block_ranges.is_empty() {
            self.inner.create_block_range_roots(block_ranges).await?;
        }
        Ok(())
    }

    async fn store_legacy_block_range_roots(
        &self,
        block_ranges: Vec<(BlockRange, MKTreeNode)>,
    ) -> StdResult<()> {
        if !block_ranges.is_empty() {
            self.inner.create_legacy_block_range_roots(block_ranges).await?;
        }
        Ok(())
    }

    async fn remove_rolled_chain_data_and_block_range(
        &self,
        slot_number: SlotNumber,
    ) -> StdResult<()> {
        self.inner
            .remove_rolled_back_blocks_transactions_and_block_range_by_slot_number(slot_number)
            .await
    }

    async fn optimize(&self) -> StdResult<()> {
        self.inner.optimize()
    }
}

#[async_trait::async_trait]
impl ChainDataPruner for SignerCardanoChainDataRepository {
    async fn prune(&self, number_of_blocks_to_keep: BlockNumber) -> StdResult<()> {
        self.inner.prune_transaction(number_of_blocks_to_keep).await
    }
}

#[async_trait::async_trait]
impl HighestStoredBlockNumberGetter for SignerCardanoChainDataRepository {
    async fn get(&self) -> StdResult<Option<BlockNumber>> {
        let highest_chain_point = self.inner.get_transaction_highest_chain_point().await?;
        Ok(highest_chain_point.map(|c| c.block_number))
    }
}

#[async_trait::async_trait]
impl<S: MKTreeStorer> LegacyBlockRangeRootRetriever<S> for SignerCardanoChainDataRepository {
    async fn retrieve_block_range_roots<'a>(
        &'a self,
        up_to_beacon: BlockNumber,
    ) -> StdResult<Box<dyn Iterator<Item = (BlockRange, MKTreeNode)> + 'a>> {
        self.inner.retrieve_legacy_block_range_roots_up_to(up_to_beacon).await
    }
}

#[async_trait::async_trait]
impl<S: MKTreeStorer> BlockRangeRootRetriever<S> for SignerCardanoChainDataRepository {
    async fn retrieve_block_range_roots<'a>(
        &'a self,
        up_to_beacon: BlockNumber,
    ) -> StdResult<Box<dyn Iterator<Item = (BlockRange, MKTreeNode)> + 'a>> {
        self.inner.retrieve_block_range_roots_up_to(up_to_beacon).await
    }

    async fn retrieve_block_ranges_nodes(
        &self,
        range: Range<BlockNumber>,
    ) -> StdResult<BTreeSet<CardanoBlockTransactionMkTreeNode>> {
        self.inner
            .get_blocks_with_transactions_in_range_blocks(range)
            .await
            .map(|v| v.into_iter().flat_map(|b| b.into_mk_tree_nodes()).collect())
    }
}

#[cfg(test)]
mod tests {
    use mithril_cardano_node_chain::chain_importer::{
        CardanoChainDataImporter, ChainDataImporter, ChainDataImporterByChunk,
    };
    use mithril_cardano_node_chain::entities::ScannedBlock;
    use mithril_cardano_node_chain::test::double::DumbBlockScanner;
    use mithril_common::crypto_helper::MKTreeStoreInMemory;
    use mithril_common::signable_builder::{CardanoTransactionsSignableBuilder, SignableBuilder};
    use mithril_common::temp_dir_create;

    use crate::database::test_helper::cardano_tx_db_connection_builder;
    use crate::services::SignerChainDataImporter;
    use crate::test::TestLogger;

    use super::*;

    fn into_transactions(blocks: &[ScannedBlock]) -> Vec<CardanoTransaction> {
        blocks.iter().flat_map(|b| b.clone().into_transactions()).collect()
    }

    fn v1_signable_builder(
        repository: Arc<SignerCardanoChainDataRepository>,
        blocks: Vec<ScannedBlock>,
    ) -> CardanoTransactionsSignableBuilder<MKTreeStoreInMemory> {
        let importer = CardanoChainDataImporter::new(
            Arc::new(DumbBlockScanner::new().forwards(vec![blocks])),
            repository.clone(),
            TestLogger::stdout(),
        );
        let chunk_importer = ChainDataImporterByChunk::new(
            repository.clone(),
            Arc::new(importer),
            BlockRange::LENGTH * 2,
            TestLogger::stdout(),
        );
        CardanoTransactionsSignableBuilder::new(
            Arc::new(SignerChainDataImporter::new(Arc::new(chunk_importer))),
            repository,
        )
    }

    #[tokio::test]
    async fn v1_signing_waits_for_the_last_block_even_when_it_has_no_transactions() {
        let pool = cardano_tx_db_connection_builder(&temp_dir_create!().join("test.db"))
            .build_pool(1)
            .unwrap();
        let repository = Arc::new(SignerCardanoChainDataRepository::new(Arc::new(pool)));
        let beacon = BlockNumber(29);
        let blocks = (0..=28)
            .map(|n| {
                ScannedBlock::new(
                    format!("block-{n}"),
                    BlockNumber(n),
                    SlotNumber(n),
                    vec![format!("tx-{n}")],
                )
            })
            .collect();
        let builder = v1_signable_builder(repository.clone(), blocks);

        let error = builder.compute_protocol_message(beacon).await.unwrap_err();
        assert!(
            error.to_string().contains("do not cover beacon 29"),
            "{error:?}"
        );

        let last_block =
            ScannedBlock::new("block-29", beacon, SlotNumber(29), Vec::<String>::new());
        let retry = v1_signable_builder(repository.clone(), vec![last_block]);
        retry.compute_protocol_message(beacon).await.unwrap();
        assert_eq!(
            2,
            repository.get_all_legacy_block_range_root().unwrap().len()
        );
    }

    #[tokio::test]
    async fn retry_after_raw_blocks_are_stored_recovers_the_v1_signing_message() {
        let beacon = BlockNumber(30);
        let blocks = [10, 20, 30].map(|height| {
            ScannedBlock::new(
                format!("block-{height}"),
                BlockNumber(height),
                SlotNumber(height),
                vec![format!("tx-{height}")],
            )
        });
        let pool = Arc::new(
            cardano_tx_db_connection_builder(&temp_dir_create!().join("test.db"))
                .build_pool(1)
                .unwrap(),
        );
        let repository = Arc::new(SignerCardanoChainDataRepository::new(pool.clone()));
        let builder = v1_signable_builder(repository.clone(), blocks.to_vec());
        let uninterrupted = builder.compute_protocol_message(beacon).await.unwrap();

        // Keep the raw blocks and the first range, as if import stopped before storing the second.
        pool.connection()
            .unwrap()
            .execute(
                "delete from block_range_root where start = 15;
                 delete from block_range_root_legacy where start = 15;",
            )
            .unwrap();

        assert_eq!(
            uninterrupted,
            builder.compute_protocol_message(beacon).await.unwrap()
        );
        assert_eq!(
            Some(BlockRange::from_block_number(BlockNumber(15))),
            repository.get_highest_block_range().await.unwrap(),
        );
    }

    #[tokio::test]
    async fn empty_legacy_ranges_survive_a_restart_and_are_recomputed_after_rollback() {
        let temp_db = temp_dir_create!().join("test.db");
        let open = || {
            let pool = cardano_tx_db_connection_builder(&temp_db).build_pool(1).unwrap();
            let repository = Arc::new(SignerCardanoChainDataRepository::new(Arc::new(pool)));
            let importer = CardanoChainDataImporter::new(
                Arc::new(DumbBlockScanner::new()),
                repository.clone(),
                TestLogger::stdout(),
            );
            (repository, importer)
        };
        let block = |n, transactions| {
            CardanoBlockWithTransactions::new(
                format!("{n:064x}"),
                BlockNumber(n),
                SlotNumber(n),
                transactions,
            )
        };
        let beacon = BlockNumber(45);
        let last_range = Some(BlockRange::from_block_number(BlockNumber(30)));
        {
            let (repository, importer) = open();
            repository
                .store_blocks_and_transactions(vec![
                    block(10, vec!["tx-10".to_string()]),
                    block(20, vec![]),
                    block(45, vec![]),
                ])
                .await
                .unwrap();
            importer.import_block_range_roots(beacon).await.unwrap();
        }

        let (repository, importer) = open();
        assert_eq!(
            last_range,
            repository.get_highest_legacy_block_range().await.unwrap()
        );
        importer.import_block_range_roots(beacon).await.unwrap();
        assert_eq!(
            1,
            repository
                .retrieve_legacy_block_range_roots_up_to(beacon)
                .await
                .unwrap()
                .count()
        );

        repository
            .remove_rolled_chain_data_and_block_range(SlotNumber(20))
            .await
            .unwrap();
        assert_eq!(
            Some(BlockRange::from_block_number(BlockNumber(0))),
            repository.get_highest_legacy_block_range().await.unwrap()
        );
        repository
            .store_blocks_and_transactions(vec![
                block(23, vec!["tx-23".to_string()]),
                block(45, vec![]),
            ])
            .await
            .unwrap();
        importer.import_block_range_roots(beacon).await.unwrap();
        assert_eq!(
            last_range,
            repository.get_highest_legacy_block_range().await.unwrap()
        );
        assert_eq!(
            2,
            repository
                .retrieve_legacy_block_range_roots_up_to(beacon)
                .await
                .unwrap()
                .count()
        );
    }

    #[tokio::test]
    async fn importing_twice_starting_with_nothing_in_a_real_db_should_yield_transactions_in_same_order()
     {
        let temp_db = temp_dir_create!().join("test.db");
        let blocks = vec![
            ScannedBlock::new(
                "block_hash-1",
                BlockNumber(10),
                SlotNumber(15),
                vec!["tx_hash-1", "tx_hash-2"],
            ),
            ScannedBlock::new(
                "block_hash-2",
                BlockNumber(20),
                SlotNumber(25),
                vec!["tx_hash-3", "tx_hash-4"],
            ),
        ];
        let up_to_block_number = blocks.last().unwrap().block_number;
        let transactions = into_transactions(&blocks);

        let (importer, repository) = {
            let connection_pool =
                Arc::new(cardano_tx_db_connection_builder(&temp_db).build_pool(1).unwrap());
            let repository = Arc::new(SignerCardanoChainDataRepository::new(connection_pool));
            let importer = CardanoChainDataImporter::new(
                Arc::new(DumbBlockScanner::new().forwards(vec![blocks.clone()])),
                repository.clone(),
                TestLogger::stdout(),
            );
            (importer, repository)
        };

        importer
            .import(up_to_block_number)
            .await
            .expect("Transactions Importer should succeed");
        let cold_imported_transactions = repository.get_all().await.unwrap();

        importer
            .import(up_to_block_number)
            .await
            .expect("Transactions Importer should succeed");
        let warm_imported_transactions = repository.get_all().await.unwrap();

        assert_eq!(transactions, cold_imported_transactions);
        assert_eq!(cold_imported_transactions, warm_imported_transactions);
    }
}
