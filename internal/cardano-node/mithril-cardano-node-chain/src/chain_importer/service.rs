use std::sync::Arc;

use anyhow::{Context, ensure};
use async_trait::async_trait;
use slog::Logger;
use tokio::{runtime::Handle, sync::Mutex, task};

use mithril_common::StdResult;
use mithril_common::entities::BlockNumber;
use mithril_common::logging::LoggerExtensions;

use crate::chain_importer::block_ranges_importer::BlockRangeImporter;
use crate::chain_importer::blocks_and_transactions_importer::BlocksTransactionsImporter;
use crate::chain_importer::{ChainDataImporter, ChainDataStore};
use crate::chain_scanner::BlockScanner;

/// Import and store Cardano chain data (transactions, blocks) and aggregate them into Merkle trees
/// for Mithril certificate generation and proof verification.
#[derive(Clone)]
pub struct CardanoChainDataImporter {
    // Signing and preloading share the same importer, including across clones.
    import_lock: Arc<Mutex<()>>,
    blocks_transactions_importer: BlocksTransactionsImporter,
    block_ranges_importer: BlockRangeImporter,
    transaction_store: Arc<dyn ChainDataStore>,
}

impl CardanoChainDataImporter {
    /// Constructor
    pub fn new(
        block_scanner: Arc<dyn BlockScanner>,
        transaction_store: Arc<dyn ChainDataStore>,
        logger: Logger,
    ) -> Self {
        let logger = logger.new_with_component_name::<Self>();
        Self {
            import_lock: Arc::default(),
            blocks_transactions_importer: BlocksTransactionsImporter::new(
                block_scanner,
                transaction_store.clone(),
                logger.clone(),
            ),
            block_ranges_importer: BlockRangeImporter::new(
                transaction_store.clone(),
                logger.clone(),
            ),
            transaction_store,
        }
    }

    async fn run(&self, up_to_beacon: BlockNumber, roots_only: bool) -> StdResult<()> {
        let importer = self.clone();
        let guard = self.import_lock.clone().lock_owned().await;
        task::spawn_blocking(move || {
            // The worker can outlive a cancelled caller. Keep the lock until its writes finish.
            let _guard = guard;
            Handle::current().block_on(async move {
                if !roots_only {
                    importer.blocks_transactions_importer.run(up_to_beacon).await?;
                    importer.transaction_store.optimize().await?;
                }

                // A scan can stop early or a rollback can invalidate the chunk importer's check.
                let tip = importer.transaction_store.get_highest_beacon().await?;
                ensure!(
                    tip.is_some_and(|point| point.block_number >= up_to_beacon),
                    "Stored blocks do not cover beacon {up_to_beacon}"
                );
                importer.block_ranges_importer.run_all(up_to_beacon).await?;
                if !roots_only {
                    importer.transaction_store.optimize().await?;
                }
                Ok(())
            })
        })
        .await
        .context("ChainDataImporter - worker thread crashed")?
    }
}

#[async_trait]
impl ChainDataImporter for CardanoChainDataImporter {
    async fn import(&self, up_to_beacon: BlockNumber) -> StdResult<()> {
        self.run(up_to_beacon, false).await
    }

    async fn import_block_range_roots(&self, up_to_beacon: BlockNumber) -> StdResult<()> {
        self.run(up_to_beacon, true).await
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use mithril_common::entities::{
        BlockRange, CardanoBlockWithTransactions, ChainPoint, SlotNumber,
    };

    use crate::chain_importer::MockChainDataStore;
    use crate::test::TestLogger;
    use crate::test::double::{DumbBlockScanner, InMemoryChainDataStore};

    use super::*;

    #[tokio::test]
    async fn recovery_rechecks_stored_blocks_after_a_concurrent_rollback() {
        let blocks = [10, 29].map(|n| {
            CardanoBlockWithTransactions::new(
                format!("{n:064x}"),
                BlockNumber(n),
                SlotNumber(n),
                vec![format!("tx-{n}")],
            )
        });
        let store = Arc::new(
            InMemoryChainDataStore::builder()
                .with_blocks_and_transactions(&blocks)
                .build(),
        );
        let scanner = DumbBlockScanner::new().backward(ChainPoint::new(
            SlotNumber(10),
            BlockNumber(10),
            format!("{:064x}", 10),
        ));
        let preloader =
            CardanoChainDataImporter::new(Arc::new(scanner), store.clone(), TestLogger::stdout());
        let signer = preloader.clone();

        // Queue recovery behind an import that rolls back before reaching its target.
        let (import, recovery) = tokio::join!(
            biased;
            preloader.import(BlockNumber(30)),
            signer.import_block_range_roots(BlockNumber(29)),
        );
        assert!(import.unwrap_err().to_string().contains("do not cover beacon 30"));
        assert!(recovery.unwrap_err().to_string().contains("do not cover beacon 29"));
        assert!(store.get_all_block_range_root().await.is_empty());
        assert!(store.get_all_legacy_block_range_root().await.is_empty());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn import_runs_database_operations_off_the_runtime_thread() {
        let runtime_thread = thread::current().id();
        let beacon = BlockNumber(29);
        let mut store = MockChainDataStore::new();
        store.expect_get_highest_beacon().times(1..).returning(move || {
            assert_ne!(runtime_thread, thread::current().id());
            Ok(Some(ChainPoint::new(SlotNumber(29), beacon, "abcd")))
        });
        store.expect_optimize().returning(|| Ok(()));
        store
            .expect_get_highest_block_range()
            .return_once(move || Ok(Some(BlockRange::from_block_number(beacon))));
        store
            .expect_get_highest_legacy_block_range()
            .return_once(move || Ok(Some(BlockRange::from_block_number(beacon))));
        let importer = CardanoChainDataImporter::new(
            Arc::new(DumbBlockScanner::new()),
            Arc::new(store),
            TestLogger::stdout(),
        );

        importer.import(beacon).await.unwrap();
    }
}
