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

                // A rollback can invalidate the chunk importer's earlier check.
                let tip = importer.transaction_store.get_highest_beacon().await?;
                if roots_only {
                    ensure!(
                        tip.as_ref().is_some_and(|point| point.block_number >= up_to_beacon),
                        "Stored blocks no longer cover beacon {up_to_beacon}"
                    );
                }
                if let Some(point) = tip {
                    importer
                        .block_ranges_importer
                        .run_all(up_to_beacon.min(point.block_number))
                        .await?;
                }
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
    use std::collections::BTreeSet;
    use std::ops::Range;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use mithril_common::crypto_helper::MKTreeNode;
    use mithril_common::entities::{
        BlockRange, CardanoBlockTransactionMkTreeNode, CardanoBlockWithTransactions,
        CardanoTransaction, ChainPoint, SlotNumber,
    };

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
        import.unwrap();
        assert!(recovery.unwrap_err().to_string().contains("no longer cover beacon"));
        assert!(store.get_all_block_range_root().await.is_empty());
        assert!(store.get_all_legacy_block_range_root().await.is_empty());
    }

    #[tokio::test]
    async fn test_import_is_non_blocking() {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        static MAX_COUNTER: usize = 25;
        static WAIT_TIME: u64 = 50;

        // Use a local set to ensure the counter-task is not dispatched on a different thread
        let local = task::LocalSet::new();
        local
            .run_until(async {
                let importer = CardanoChainDataImporter::new(
                    Arc::new(DumbBlockScanner::new()),
                    Arc::new(BlockingRepository {
                        wait_time: Duration::from_millis(WAIT_TIME),
                    }),
                    TestLogger::stdout(),
                );

                let importer_future = importer.import(BlockNumber(100));
                let counter_task = task::spawn_local(async {
                    while COUNTER.load(std::sync::atomic::Ordering::SeqCst) < MAX_COUNTER {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                        COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                });
                importer_future.await.unwrap();

                counter_task.abort();
            })
            .await;

        assert_eq!(
            MAX_COUNTER,
            COUNTER.load(std::sync::atomic::Ordering::SeqCst)
        );

        struct BlockingRepository {
            wait_time: Duration,
        }

        impl BlockingRepository {
            fn block_thread(&self) {
                std::thread::sleep(self.wait_time);
            }
        }

        #[async_trait]
        impl ChainDataStore for BlockingRepository {
            async fn get_highest_beacon(&self) -> StdResult<Option<ChainPoint>> {
                self.block_thread();
                Ok(None)
            }

            async fn get_highest_block_range(&self) -> StdResult<Option<BlockRange>> {
                self.block_thread();
                Ok(None)
            }

            async fn get_highest_legacy_block_range(&self) -> StdResult<Option<BlockRange>> {
                self.block_thread();
                Ok(None)
            }

            async fn mark_empty_legacy_block_range(&self, _: BlockRange) -> StdResult<()> {
                Ok(())
            }

            async fn store_blocks_and_transactions(
                &self,
                _: Vec<CardanoBlockWithTransactions>,
            ) -> StdResult<()> {
                self.block_thread();
                Ok(())
            }

            async fn get_blocks_and_transactions_in_range(
                &self,
                _range: Range<BlockNumber>,
            ) -> StdResult<BTreeSet<CardanoBlockTransactionMkTreeNode>> {
                self.block_thread();
                Ok(BTreeSet::new())
            }

            async fn get_transactions_in_range(
                &self,
                _: Range<BlockNumber>,
            ) -> StdResult<Vec<CardanoTransaction>> {
                self.block_thread();
                Ok(vec![])
            }

            async fn store_block_range_roots(
                &self,
                _block_ranges: Vec<(BlockRange, MKTreeNode)>,
            ) -> StdResult<()> {
                self.block_thread();
                Ok(())
            }

            async fn store_legacy_block_range_roots(
                &self,
                _: Vec<(BlockRange, MKTreeNode)>,
            ) -> StdResult<()> {
                self.block_thread();
                Ok(())
            }

            async fn remove_rolled_chain_data_and_block_range(
                &self,
                _: SlotNumber,
            ) -> StdResult<()> {
                self.block_thread();
                Ok(())
            }

            async fn optimize(&self) -> StdResult<()> {
                self.block_thread();
                Ok(())
            }
        }
    }
}
