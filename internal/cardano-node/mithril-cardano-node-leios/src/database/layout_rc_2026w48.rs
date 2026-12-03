use anyhow::Context;
use sqlite::{Connection, State};

use mithril_common::StdResult;

use super::LeiosImmutableDatabaseLayout;

/// Layout of the LeiosDB immutable partition of the `rc-2026w48` release of the Leios node.
///
/// One `ebs` table with a row per announced endorser block: its body, the bounds of its transactions,
/// the concatenated transactions (`txs`) and one byte per transaction telling whether it is written (`txWritten`).
pub struct LayoutRc2026w48;

impl LeiosImmutableDatabaseLayout for LayoutRc2026w48 {
    fn name(&self) -> &'static str {
        "rc-2026w48"
    }

    fn has_closure(&self, connection: &Connection, endorser_block_hash: &str) -> StdResult<bool> {
        let hash_bytes = hex::decode(endorser_block_hash)
            .with_context(|| format!("Invalid endorser block hash '{endorser_block_hash}'"))?;
        let mut statement = connection
            .prepare("SELECT 1 FROM ebs WHERE ebHashBytes = ? AND instr(txWritten, x'00') = 0")
            .with_context(|| "Could not prepare the closure query")?;
        statement.bind((1, hash_bytes.as_slice()))?;

        Ok(statement.next()? == State::Row)
    }
}

#[cfg(test)]
mod tests {
    use mithril_common::test::TempDir;

    use crate::database::LeiosImmutableDatabase;

    use super::*;

    const ENDORSER_BLOCK_HASH: &str =
        "2e741e0deda013263bf8d89c4aea9c57d48f9862f3a05a19bdfc6c32a4b26d65";

    fn database_with_endorser_block(test_name: &str, transactions_written: &str) -> Connection {
        let db_directory = TempDir::create("layout_rc_2026w48", test_name);
        let connection =
            sqlite::open(db_directory.join(LeiosImmutableDatabase::FILE_NAME)).unwrap();
        connection
            .execute(format!(
                "CREATE TABLE ebs (ebSlot INTEGER NOT NULL, ebHashBytes BLOB NOT NULL, txWritten BLOB NOT NULL, txBounds BLOB NOT NULL, body BLOB NOT NULL, txs BLOB NOT NULL, PRIMARY KEY (ebSlot, ebHashBytes));
                 INSERT INTO ebs (ebSlot, ebHashBytes, txWritten, txBounds, body, txs) VALUES (1, x'{ENDORSER_BLOCK_HASH}', x'{transactions_written}', x'00', x'00', x'00');"
            ))
            .unwrap();

        connection
    }

    #[test]
    fn has_the_closure_of_an_endorser_block_with_all_transactions_written() {
        let connection = database_with_endorser_block("has_closure", "010101");

        let has_closure = LayoutRc2026w48.has_closure(&connection, ENDORSER_BLOCK_HASH).unwrap();

        assert!(has_closure);
    }

    #[test]
    fn has_no_closure_for_an_endorser_block_with_a_transaction_not_written() {
        let connection = database_with_endorser_block("transaction_not_written", "010001");

        let has_closure = LayoutRc2026w48.has_closure(&connection, ENDORSER_BLOCK_HASH).unwrap();

        assert!(!has_closure);
    }

    #[test]
    fn has_no_closure_for_an_unknown_endorser_block() {
        let connection = database_with_endorser_block("has_no_closure", "010101");

        let has_closure = LayoutRc2026w48.has_closure(&connection, &"0".repeat(64)).unwrap();

        assert!(!has_closure);
    }

    #[test]
    fn fails_on_an_endorser_block_hash_that_is_not_hex() {
        let connection = database_with_endorser_block("not_hex", "010101");

        LayoutRc2026w48
            .has_closure(&connection, "not-hex")
            .expect_err("should fail on a non hex hash");
    }
}
