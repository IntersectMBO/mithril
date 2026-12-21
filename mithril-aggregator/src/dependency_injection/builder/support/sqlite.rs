use anyhow::{Context, anyhow};

use mithril_persistence::database::{ApplicationNodeType, SqlMigration};
use mithril_persistence::sqlite::{
    ConnectionBuilder, ConnectionOptions, SqliteConnection, SqliteConnectionPool,
};
use std::sync::Arc;

use crate::dependency_injection::builder::{
    SQLITE_FILE, SQLITE_FILE_CARDANO_TRANSACTION, SQLITE_MONITORING_FILE,
};
use crate::dependency_injection::{DependenciesBuilder, DependenciesBuilderError, Result};
use crate::{ExecutionEnvironment, get_dependency};

impl DependenciesBuilder {
    /// Check if a sqlite database exists, without creating it nor its directory.
    ///
    /// Always succeed if in test environment, and the database is in memory.
    fn ensure_sqlite_db_exists(&self, sqlite_file_name: &str) -> Result<()> {
        let store_directory = self.configuration.data_stores_directory();
        match self.configuration.environment() {
            ExecutionEnvironment::Test if store_directory.to_string_lossy() == ":memory:" => Ok(()),
            _ => store_directory.join(sqlite_file_name).exists().ok_or(
                anyhow!(
                    "The database '{}' does not exist",
                    store_directory.join(sqlite_file_name).display()
                )
                .into(),
            ),
        }
    }

    fn setup_connection_builder(
        &self,
        sqlite_file_name: &str,
        migrations: Vec<SqlMigration>,
    ) -> ConnectionBuilder {
        let logger = self.root_logger();
        let connection_builder = match self.configuration.environment() {
            ExecutionEnvironment::Test
                if self.configuration.data_stores_directory().to_string_lossy() == ":memory:" =>
            {
                ConnectionBuilder::open_memory()
            }
            _ => ConnectionBuilder::open_file(
                &self.configuration.get_sqlite_dir().join(sqlite_file_name),
            ),
        };

        connection_builder
            .with_node_type(ApplicationNodeType::Aggregator)
            .with_options(&[
                ConnectionOptions::EnableForeignKeys,
                ConnectionOptions::EnableWriteAheadLog,
            ])
            .with_logger(logger.clone())
            .with_migrations(migrations)
    }

    fn build_sqlite_connection(
        &self,
        sqlite_file_name: &str,
        migrations: Vec<SqlMigration>,
    ) -> Result<SqliteConnection> {
        self.setup_connection_builder(sqlite_file_name, migrations)
            .build()
            .map_err(|e| DependenciesBuilderError::Initialization {
                message: "SQLite initialization: failed to build connection.".to_string(),
                error: Some(e),
            })
    }

    /// Execute cleanup operations on SQLite connections
    pub async fn drop_sqlite_connections(&self) {
        if let Some(connection) = &self.sqlite_connection {
            let _ = connection.execute("pragma analysis_limit=400; pragma optimize;");
        }

        if let Some(pool) = &self.sqlite_connection_cardano_transaction_pool
            && let Ok(connection) = pool.connection()
        {
            let _ = connection.execute("pragma analysis_limit=400; pragma optimize;");
        }
    }

    /// Get SQLite connection
    pub async fn get_sqlite_connection(&mut self) -> Result<Arc<SqliteConnection>> {
        get_dependency!(
            self.sqlite_connection = Arc::new(self.build_sqlite_connection(
                SQLITE_FILE,
                crate::database::migration::get_migrations(),
            )?)
        )
    }

    /// Check if the main SQLite database file exists (always true in memory, in the test environment)
    pub fn ensure_main_sqlite_db_exists(&self) -> Result<()> {
        self.ensure_sqlite_db_exists(SQLITE_FILE)
    }

    /// Get EventStore SQLite connection
    pub async fn get_event_store_sqlite_connection(&mut self) -> Result<Arc<SqliteConnection>> {
        get_dependency!(
            self.sqlite_connection_event_store = Arc::new(self.build_sqlite_connection(
                SQLITE_MONITORING_FILE,
                crate::event_store::database::migration::get_migrations(),
            )?)
        )
    }

    async fn build_sqlite_connection_cardano_transaction_pool(
        &mut self,
    ) -> Result<Arc<SqliteConnectionPool>> {
        let connection_pool_size = self
            .configuration
            .cardano_transactions_database_connection_pool_size();

        let connection_pool = self.setup_connection_builder(
            SQLITE_FILE_CARDANO_TRANSACTION,
            mithril_persistence::database::cardano_transaction_migration::get_migrations(),
        ).build_pool(connection_pool_size)
            .with_context(|| {
                "Dependencies Builder can not build SQLite connection pool for Cardano transactions"
            })
            ?;

        Ok(Arc::new(connection_pool))
    }

    /// Get SQLite connection pool for the cardano transactions store
    pub async fn get_sqlite_connection_cardano_transaction_pool(
        &mut self,
    ) -> Result<Arc<SqliteConnectionPool>> {
        get_dependency!(self.sqlite_connection_cardano_transaction_pool)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use mithril_common::temp_dir_create;

    use crate::ServeCommandConfiguration;

    use super::*;

    fn builder(
        environment: ExecutionEnvironment,
        data_stores_directory: PathBuf,
    ) -> DependenciesBuilder {
        let config = ServeCommandConfiguration {
            environment,
            data_stores_directory,
            ..ServeCommandConfiguration::new_sample(temp_dir_create!())
        };

        DependenciesBuilder::new_with_stdout_logger(Arc::new(config))
    }

    #[test]
    fn ensure_sqlite_db_exists_succeeds_if_the_database_file_exists() {
        let stores_directory = temp_dir_create!();
        std::fs::File::create(stores_directory.join("test.sqlite3")).unwrap();

        builder(ExecutionEnvironment::Production, stores_directory)
            .ensure_sqlite_db_exists("test.sqlite3")
            .unwrap();
    }

    #[test]
    fn ensure_sqlite_db_exists_fails_without_creating_anything_if_the_database_file_does_not_exist()
    {
        let stores_directory = temp_dir_create!().join("missing");

        let error = builder(ExecutionEnvironment::Production, stores_directory.clone())
            .ensure_sqlite_db_exists("test.sqlite3")
            .unwrap_err();

        assert!(
            error
                .to_string()
                .contains(&stores_directory.join("test.sqlite3").display().to_string()),
            "unexpected error: {error:?}"
        );
        assert!(!stores_directory.exists());
    }

    #[test]
    fn ensure_sqlite_db_exists_succeeds_for_an_in_memory_database_only_in_test_environment() {
        builder(ExecutionEnvironment::Test, PathBuf::from(":memory:"))
            .ensure_sqlite_db_exists("test.sqlite3")
            .unwrap();
        builder(ExecutionEnvironment::Production, PathBuf::from(":memory:"))
            .ensure_sqlite_db_exists("test.sqlite3")
            .unwrap_err();
    }
}
