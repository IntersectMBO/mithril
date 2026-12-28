//! Migration module for cardano transactions store
//!
use crate::database::SqlMigration;

/// Get all the migrations required by this version of the software.
/// There shall be one migration per database version. There could be several
/// statements per migration.
pub fn get_migrations() -> Vec<SqlMigration> {
    vec![
        // Migration 1
        // Add the `cardano_tx` table.
        SqlMigration::new(
            1,
            r#"
create table cardano_tx (
    transaction_hash        text      not null,
    block_number            integer   not null,
    immutable_file_number   integer   not null,
    primary key (transaction_hash)
);

create unique index cardano_tx_immutable_file_number_index on cardano_tx(immutable_file_number);
"#,
        ),
        // Migration 2
        // Fix the `cardano_tx` table index on immutable_file number, incorrectly marked as unique.
        SqlMigration::new(
            2,
            r#"
-- remove all data from the cardano tx table since a lot of transactions where missing for each
-- block and we rely on their insert order.
delete from cardano_tx;

drop index cardano_tx_immutable_file_number_index;
create index cardano_tx_immutable_file_number_index on cardano_tx(immutable_file_number);

vacuum;
"#,
        ),
        // Migration 3
        // Add `slot_number` and `block_hash` columns to `cardano_tx`.
        SqlMigration::new(
            3,
            r#"
-- remove all data from the cardano tx table since the new columns are mandatory
delete from cardano_tx;

alter table cardano_tx add column slot_number integer not null;
alter table cardano_tx add column block_hash text not null;

vacuum;
        "#,
        ),
        // Migration 4
        // Add index on `block_number` column of `cardano_tx` table
        SqlMigration::new(
            4,
            r#"
create index block_number_index on cardano_tx(block_number);
"#,
        ),
        // Migration 5
        // Add `block_range_root` table
        SqlMigration::new(
            5,
            r#"
create table block_range_root (
    start         integer   not null,
    end           integer   not null,
    merkle_root   text      not null,
    primary key (start, end)
);
"#,
        ),
        // Migration 6
        // Add composite index on `block_number/transaction_hash` column of `cardano_tx` table
        // Truncate `block_range_root` table after changing the order of retrieval of the transactions
        SqlMigration::new(
            6,
            r#"
create index block_number_transaction_hash_index on cardano_tx(block_number, transaction_hash);

-- remove all data from the block_range_root table since the order used to create them has changed
delete from block_range_root;

vacuum;
"#,
        ),
        // Migration 7
        // Enable full `auto_vacuum` on the database to prevent the database from growing
        // indefinitely since data is often deleted with chain rollbacks or, only on signers,
        // transactions pruning.
        SqlMigration::new(
            7,
            r#"
-- 'pragma auto_vacuum = full' can't be applied to an existing database, so we need to recreate
-- the database by using 'vacuum'.
pragma auto_vacuum = full;
vacuum;
"#,
        ),
        // Migration 8
        // Remove Immutable File Number in Cardano Transaction
        SqlMigration::new(
            8,
            r#"
drop index cardano_tx_immutable_file_number_index;
alter table cardano_tx drop column immutable_file_number;
 "#,
        ),
        // Migration 9
        // Truncate Cardano transactions related tables to avoid data inconsistency
        // with previous versions of the nodes.
        SqlMigration::new(
            9,
            r#"
delete from cardano_tx;
delete from block_range_root;
vacuum;
 "#,
        ),
        // Migration 10
        // - rename `block_range_root` table to `block_range_root_legacy` (for the deprecated `CardanoTransactions` signed entity)
        // - add `block_range_root` table (for the new `CardanoBlocksTransactions` signed entity)
        // - add `cardano_block` (block_number, block_hash, slot_number)
        // - update `cardano_tx` to set a foreign key `cardano_block` table
        // - Truncate Cardano transactions related tables to force re-import of Cardano chain data to fill the `cardano_block` table
        SqlMigration::new(
            10,
            r#"
drop table cardano_tx;
delete from block_range_root;
vacuum;

alter table block_range_root rename to block_range_root_legacy;

create table block_range_root (
    start         integer   not null,
    end           integer   not null,
    merkle_root   text      not null,
    primary key (start, end)
);

create table cardano_block (
    block_hash text not null,
    block_number integer not null,
    slot_number integer not null,
    primary key (block_hash)
);
create unique index cardano_block_slot_number_index on cardano_block(slot_number);
-- IMPORTANT: this index is used in an `indexed by` clause in the `get_cardano_block_with_transactions`
-- query, don't remove it and update the query if you change the index name.
create unique index cardano_block_block_number_index on cardano_block(block_number);

create table cardano_tx (
    transaction_hash text not null,
    block_hash text not null,
    primary key (transaction_hash),
    foreign key (block_hash) references cardano_block(block_hash) on delete cascade
);
create index block_hash_transaction_hash_index on cardano_tx(block_hash, transaction_hash);
"#,
        ),
        // Migration 11. Empty legacy ranges contribute no leaves to the signed map.
        SqlMigration::new(
            11,
            r#"
create table block_range_root_legacy_progress (
    id integer primary key check (id = 1),
    start integer not null
);
"#,
        ),
    ]
}
