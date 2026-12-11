use sqlite::Value;

use mithril_common::entities::{BlockNumber, BlockRange};

use crate::database::record::BlockRangeRootRecord;
use crate::sqlite::{Query, SourceAlias, SqLiteEntity, WhereCondition};

/// Simple queries to retrieve [BlockRangeRootRecord] from the sqlite database.
pub struct GetBlockRangeRootQuery {
    condition: WhereCondition,
}

impl GetBlockRangeRootQuery {
    pub fn all() -> Self {
        Self {
            condition: WhereCondition::default(),
        }
    }

    pub fn fully_covered_at(block_number: BlockNumber) -> Self {
        // The range containing the next block is the first range we cannot reuse.
        let first_incomplete_start = BlockRange::start(BlockNumber(block_number.saturating_add(1)));
        Self {
            condition: WhereCondition::new(
                "start < ?*",
                vec![Value::Integer(
                    i64::try_from(first_incomplete_start).unwrap_or(i64::MAX),
                )],
            ),
        }
    }

    pub fn highest() -> Self {
        Self {
            condition: WhereCondition::new("end = (select max(end) from block_range_root)", vec![]),
        }
    }
}

impl Query for GetBlockRangeRootQuery {
    type Entity = BlockRangeRootRecord;

    fn filters(&self) -> WhereCondition {
        self.condition.clone()
    }

    fn get_definition(&self, condition: &str) -> String {
        let aliases = SourceAlias::new(&[("{:block_range_root:}", "block_range_root")]);
        let projection = Self::Entity::get_projection().expand(aliases);

        format!("select {projection} from block_range_root where {condition} order by start, end")
    }
}

#[cfg(test)]
mod tests {
    use mithril_common::crypto_helper::MKTreeNode;

    use crate::database::query::GetBlockRangeRootQuery;
    use crate::database::query::block_range_root::test_helper::insert_block_range_roots;
    use crate::database::test_helper::cardano_tx_db_connection;
    use crate::sqlite::ConnectionExtensions;

    use super::*;

    fn block_range_root_dataset() -> Vec<BlockRangeRootRecord> {
        [
            (
                BlockRange::from_block_number(BlockNumber(15)),
                MKTreeNode::from_hex("AAAA").unwrap(),
            ),
            (
                BlockRange::from_block_number(BlockNumber(30)),
                MKTreeNode::from_hex("BBBB").unwrap(),
            ),
            (
                BlockRange::from_block_number(BlockNumber(45)),
                MKTreeNode::from_hex("CCCC").unwrap(),
            ),
        ]
        .into_iter()
        .map(BlockRangeRootRecord::from)
        .collect()
    }

    #[test]
    fn test_get_fully_covered_at_with_empty_db() {
        let connection = cardano_tx_db_connection().unwrap();

        let cursor: Vec<BlockRangeRootRecord> = connection
            .fetch_collect(GetBlockRangeRootQuery::fully_covered_at(BlockNumber(100)))
            .unwrap();
        assert_eq!(Vec::<BlockRangeRootRecord>::new(), cursor);
    }

    #[test]
    fn test_get_fully_covered_at_higher_than_the_highest_stored_block_range() {
        let connection = cardano_tx_db_connection().unwrap();
        let dataset = block_range_root_dataset();
        insert_block_range_roots(&connection, dataset.clone());

        let cursor: Vec<BlockRangeRootRecord> = connection
            .fetch_collect(GetBlockRangeRootQuery::fully_covered_at(BlockNumber(
                u64::MAX,
            )))
            .unwrap();

        assert_eq!(dataset, cursor);
    }

    #[test]
    fn returns_a_range_starting_at_45_only_once_its_last_block_is_covered() {
        let connection = cardano_tx_db_connection().unwrap();
        let dataset = block_range_root_dataset();
        insert_block_range_roots(&connection, dataset.clone());

        for (beacon, expected_count) in [(44, 2), (45, 2), (47, 2), (58, 2), (59, 3), (60, 3)] {
            let roots: Vec<BlockRangeRootRecord> = connection
                .fetch_collect(GetBlockRangeRootQuery::fully_covered_at(BlockNumber(
                    beacon,
                )))
                .unwrap();

            assert_eq!(&dataset[..expected_count], &roots, "beacon {beacon}");
        }
    }

    #[test]
    fn test_get_highest_with_empty_db() {
        let connection = cardano_tx_db_connection().unwrap();

        let cursor: Option<BlockRangeRootRecord> =
            connection.fetch_first(GetBlockRangeRootQuery::highest()).unwrap();
        assert_eq!(None, cursor);
    }

    #[test]
    fn test_get_highest() {
        let connection = cardano_tx_db_connection().unwrap();
        let dataset = block_range_root_dataset();
        insert_block_range_roots(&connection, dataset.clone());

        let cursor: Option<BlockRangeRootRecord> =
            connection.fetch_first(GetBlockRangeRootQuery::highest()).unwrap();
        assert_eq!(dataset.last().cloned(), cursor);
    }
}
