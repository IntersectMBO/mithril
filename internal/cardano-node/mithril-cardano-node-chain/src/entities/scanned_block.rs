use pallas_traverse::MultiEraBlock;
use std::fmt::{Debug, Formatter};

use mithril_common::entities::{
    BlockHash, BlockNumber, CardanoBlockWithTransactions, CardanoTransaction, ChainPoint,
    SlotNumber, TransactionHash,
};

/// A block scanned from a Cardano database
#[derive(Clone, PartialEq)]
pub struct ScannedBlock {
    /// Block hash
    pub block_hash: Vec<u8>,
    /// Block number
    pub block_number: BlockNumber,
    /// Slot number of the block
    pub slot_number: SlotNumber,
    /// Hashes of the transactions in the block, each Dijkstra sub-transaction listed after its
    /// parent transaction when that parent is valid
    pub transactions_hashes: Vec<TransactionHash>,
}

impl ScannedBlock {
    /// Scanned block factory
    pub fn new<B: Into<Vec<u8>>, T: Into<TransactionHash>>(
        block_hash: B,
        block_number: BlockNumber,
        slot_number: SlotNumber,
        transaction_hashes: Vec<T>,
    ) -> Self {
        Self {
            block_hash: block_hash.into(),
            block_number,
            slot_number,
            transactions_hashes: transaction_hashes.into_iter().map(|h| h.into()).collect(),
        }
    }

    pub(crate) fn convert(multi_era_block: MultiEraBlock) -> Self {
        let mut transactions = Vec::new();
        for tx in &multi_era_block.txs() {
            transactions.push(tx.hash().to_string());
            if tx.is_valid() {
                for sub_transaction in &tx.sub_transactions() {
                    transactions.push(sub_transaction.hash().to_string());
                }
            }
        }

        Self::new(
            *multi_era_block.hash(),
            BlockNumber(multi_era_block.number()),
            SlotNumber(multi_era_block.slot()),
            transactions,
        )
    }

    /// Number of transactions in the block
    pub fn transactions_len(&self) -> usize {
        self.transactions_hashes.len()
    }

    /// Returns the block hash as a hex string.
    pub fn block_hash_hex(&self) -> BlockHash {
        hex::encode(&self.block_hash)
    }

    /// Convert the scanned block into a list of Cardano transactions.
    ///
    /// Consume the block.
    pub fn into_transactions(self) -> Vec<CardanoTransaction> {
        let block_hash = self.block_hash_hex();
        self.transactions_hashes
            .into_iter()
            .map(|transaction_hash| {
                CardanoTransaction::new(
                    transaction_hash,
                    self.block_number,
                    self.slot_number,
                    block_hash.clone(),
                )
            })
            .collect::<Vec<_>>()
    }
}

impl Debug for ScannedBlock {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("ScannedBlock");
        debug
            .field("block_hash", &self.block_hash_hex())
            .field("block_number", &self.block_number)
            .field("slot_number", &self.slot_number)
            .field("transactions_hashes", &self.transactions_hashes)
            .finish()
    }
}

impl From<&ScannedBlock> for ChainPoint {
    fn from(scanned_block: &ScannedBlock) -> Self {
        ChainPoint::new(
            scanned_block.slot_number,
            scanned_block.block_number,
            scanned_block.block_hash_hex(),
        )
    }
}

impl From<ScannedBlock> for CardanoBlockWithTransactions {
    fn from(value: ScannedBlock) -> Self {
        CardanoBlockWithTransactions::new(
            value.block_hash_hex(),
            value.block_number,
            value.slot_number,
            value.transactions_hashes,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CBOR encoding of the boolean `true`
    const CBOR_TRUE: u8 = 0xf5;

    /// CBOR encoding of the boolean `false`
    const CBOR_FALSE: u8 = 0xf4;

    /// Offset from the end of the `dijkstra1.block` fixture of the validity flag of its only
    /// top-level transaction
    const VALIDITY_FLAG_OFFSET_FROM_END: usize = 3;

    fn scanned_block_from_hex_fixture(fixture: &str) -> ScannedBlock {
        let raw_block = hex::decode(fixture).unwrap();
        let multi_era_block = MultiEraBlock::decode(&raw_block).unwrap();

        ScannedBlock::convert(multi_era_block)
    }

    #[test]
    fn block_hash_hex() {
        let block = ScannedBlock::new(
            vec![1, 2, 3],
            BlockNumber(10),
            SlotNumber(50),
            vec!["tx_hash"],
        );
        assert_eq!("010203", block.block_hash_hex());
    }

    #[test]
    fn convert_lists_the_sub_transactions_of_a_dijkstra_block_after_their_parent() {
        let block =
            scanned_block_from_hex_fixture(include_str!("../../tests/assets/dijkstra1.block"));

        assert_eq!(
            block.block_hash_hex(),
            "42d243a13d0a959277f46fd595e2a75eb5b3617499b32d159648a6a882a63d2b"
        );
        assert_eq!(block.block_number, BlockNumber(506));
        assert_eq!(block.slot_number, SlotNumber(506));
        assert_eq!(
            block.transactions_hashes,
            vec![
                "1d4171587d79fd813d23ff861af35944a9234ecd5817044322f4e7761fe163b6".to_string(),
                "e94cd3ff567e0f16c5b7a3ad53a6ccb9bb436316f2025c747b4727bc34f2402a".to_string(),
            ]
        );
    }

    #[test]
    fn convert_skips_the_sub_transactions_of_an_invalid_dijkstra_transaction() {
        let mut raw_block =
            hex::decode(include_str!("../../tests/assets/dijkstra1.block")).unwrap();
        let validity_flag_offset = raw_block.len() - VALIDITY_FLAG_OFFSET_FROM_END;
        assert_eq!(raw_block[validity_flag_offset], CBOR_TRUE);
        raw_block[validity_flag_offset] = CBOR_FALSE;
        let multi_era_block = MultiEraBlock::decode(&raw_block).unwrap();

        let block = ScannedBlock::convert(multi_era_block);

        assert_eq!(
            block.transactions_hashes,
            vec!["1d4171587d79fd813d23ff861af35944a9234ecd5817044322f4e7761fe163b6".to_string()]
        );
    }

    #[test]
    fn convert_lists_only_the_top_level_transactions_of_a_dijkstra_block_without_sub_transactions()
    {
        let block =
            scanned_block_from_hex_fixture(include_str!("../../tests/assets/dijkstra2.block"));

        assert_eq!(
            block.block_hash_hex(),
            "90bbd0152b3d17e3075c7d6e7335d785417b4e6f3f62012856b2d0ecc51ba97a"
        );
        assert_eq!(block.block_number, BlockNumber(463));
        assert_eq!(
            block.transactions_hashes,
            vec![
                "3270285e31ff42702824144b1ea992f70d4369004e89bf9e4f8b5537465cd312".to_string(),
                "f88db064283af5bbbca5942e4dd7fe253af6e65c1305215cff6c886da875dd6d".to_string(),
            ]
        );
    }

    #[test]
    fn convert_keeps_the_transactions_of_a_pre_dijkstra_block() {
        let raw_block = hex::decode(include_str!("../../tests/assets/shelley1.block")).unwrap();
        let multi_era_block = MultiEraBlock::decode(&raw_block).unwrap();
        let expected: Vec<String> =
            multi_era_block.txs().iter().map(|tx| tx.hash().to_string()).collect();

        let block = ScannedBlock::convert(multi_era_block);

        assert!(!expected.is_empty());
        assert_eq!(block.transactions_hashes, expected);
    }
}
