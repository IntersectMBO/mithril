use std::{collections::HashMap, path::PathBuf, sync::Arc};

use anyhow::Context;
use clap::Parser;
use config::{ConfigBuilder, Map, Source, Value, builder::DefaultState};
use serde::Deserialize;
use slog::{Logger, debug};

use mithril_cli_helper::{register_config_value, register_config_value_option};
use mithril_common::{
    StdResult,
    certificate_chain::CertificateVerifier,
    entities::{Certificate, HexEncodedGenesisVerificationKey},
};
use mithril_doc::{Documenter, StructDoc};
use mithril_persistence::sqlite::{
    ConnectionExtensions, SqliteCleaner, SqliteCleaningTask, SqliteConnection,
};

use crate::{
    ConfigurationSource, ExecutionEnvironment, configuration::MINIMUM_EPOCH_RETENTION_LIMIT,
    dependency_injection::DependenciesBuilder, tools::CertificatePruner,
};

#[derive(Debug, Clone, Deserialize, Documenter)]
pub struct PruneCertificatesCommandConfiguration {
    /// Directory to store aggregator databases
    #[example = "`./mithril-aggregator/stores`"]
    pub data_stores_directory: PathBuf,

    /// Genesis verification key
    pub genesis_verification_key: HexEncodedGenesisVerificationKey,

    /// URL of the signed circuit verification key registry enforced on the certificates whose
    /// aggregate signature type requires it.
    ///
    /// A `file://` URL reads the registry from a local file (tests and local deployments). An
    /// empty URL means no registry source.
    #[example = "`https://raw.githubusercontent.com/IntersectMBO/mithril/main/mithril-infra/configuration/release-mainnet/circuit-verification-key-registry.json`"]
    pub circuit_verification_key_registry_url: Option<String>,
}

impl ConfigurationSource for PruneCertificatesCommandConfiguration {
    fn environment(&self) -> ExecutionEnvironment {
        ExecutionEnvironment::Production
    }

    fn data_stores_directory(&self) -> PathBuf {
        self.data_stores_directory.clone()
    }

    fn genesis_verification_key(&self) -> HexEncodedGenesisVerificationKey {
        self.genesis_verification_key.clone()
    }

    fn circuit_verification_key_registry_url(&self) -> Option<String> {
        self.circuit_verification_key_registry_url
            .clone()
            .filter(|url| !url.is_empty())
    }
}

/// Prune certificates command.
#[derive(Parser, Debug, Clone)]
pub struct PruneCertificatesCommand {
    /// Directory of the aggregator databases
    ///
    /// Defaults to the `data_stores_directory` of the configuration, which can be set with the
    /// `DATA_STORES_DIRECTORY` environment variable.
    #[clap(long = "stores-directory")]
    data_stores_directory: Option<PathBuf>,

    /// Number of epochs, before the epoch of the latest certificate, for which all the
    /// certificates are kept
    #[clap(
        long,
        default_value_t = 5,
        value_parser = clap::value_parser!(u64).range(MINIMUM_EPOCH_RETENTION_LIMIT..)
    )]
    retention: u64,

    /// Only print the number of records that would be pruned, without pruning them
    #[clap(long)]
    dry_run: bool,
}

impl Source for PruneCertificatesCommand {
    fn clone_into_box(&self) -> Box<dyn Source + Send + Sync> {
        Box::new(self.clone())
    }

    fn collect(&self) -> Result<Map<String, Value>, config::ConfigError> {
        let mut result = Map::new();
        let namespace = "clap arguments".to_string();

        register_config_value_option!(
            result,
            &namespace,
            self.data_stores_directory,
            |v: PathBuf| format!("{}", v.to_string_lossy())
        );

        Ok(result)
    }
}

impl PruneCertificatesCommand {
    pub async fn execute(
        &self,
        root_logger: Logger,
        config_builder: ConfigBuilder<DefaultState>,
    ) -> StdResult<()> {
        let config: PruneCertificatesCommandConfiguration = config_builder
            .add_source(self.clone())
            .build()
            .with_context(|| "configuration build error")?
            .try_deserialize()
            .with_context(|| "configuration deserialize error")?;
        debug!(root_logger, "PRUNE CERTIFICATES command"; "config" => format!("{config:?}"));
        eprintln!("WARNING: The mithril aggregator must be stopped before running this command");
        eprintln!("WARNING: It is strongly recommended to backup the database beforehand");
        eprintln!();

        let stores_directory = config.data_stores_directory.clone();
        println!("Stores directory: {}", stores_directory.display());

        let mut dependencies_builder =
            DependenciesBuilder::new(root_logger.clone(), Arc::new(config));

        // Checked before building the dependencies, which would create an empty database
        dependencies_builder.ensure_main_sqlite_db_exists()?;

        let connection = dependencies_builder
            .create_tools_command_container()
            .await
            .with_context(|| "Failed to create the tools command dependencies container")?
            .db_connection;
        // Built before pruning, so that an invalid configuration is detected before any change
        let certificate_verifier = dependencies_builder
            .get_certificate_verifier()
            .await
            .with_context(|| "Failed to create the certificate verifier")?;

        let certificate_repository = dependencies_builder.get_certificate_repository().await?;
        // Never pruned since it is in the reference epoch
        let Some(latest_certificate) = certificate_repository
            .get_latest_certificates::<Certificate>(1)
            .await?
            .pop()
        else {
            println!("Nothing to prune: no certificate in the database");
            return Ok(());
        };
        let reference_epoch = latest_certificate.epoch;
        let pruner =
            CertificatePruner::new(certificate_repository, self.retention, root_logger.clone());
        println!(
            "Epoch of the latest certificate: {reference_epoch}, retention: {} epochs",
            self.retention
        );

        if self.dry_run {
            let summary = pruner.count_prunable(reference_epoch).await?;
            println!(
                "Dry run: {} certificates and {} signed entities would be pruned",
                summary.certificates, summary.signed_entities
            );

            Ok(())
        } else {
            Self::execute_pruning(
                root_logger,
                &connection,
                pruner,
                certificate_verifier.as_ref(),
                latest_certificate,
            )
            .await
        }
    }

    async fn execute_pruning(
        root_logger: Logger,
        connection: &SqliteConnection,
        pruner: CertificatePruner,
        certificate_verifier: &dyn CertificateVerifier,
        latest_certificate: Certificate,
    ) -> StdResult<()> {
        let size_before = Self::database_size_in_mib(connection)?;

        println!("Pruning the certificates");
        let summary = pruner.prune(latest_certificate.epoch).await?;
        println!(
            "Pruned {} certificates and {} signed entities",
            summary.certificates, summary.signed_entities
        );
        println!(
            "Verifying the certificate chain from the latest certificate: {}",
            latest_certificate.hash
        );
        certificate_verifier
            .verify_certificate_chain(latest_certificate)
            .await
            .with_context(|| {
                "The certificate chain is invalid after pruning, restore the database from its backup"
            })?;
        println!("The certificate chain is valid");

        println!("Vacuuming the database, this can take a while");
        SqliteCleaner::new(connection)
            .with_logger(root_logger)
            .with_tasks(&[SqliteCleaningTask::Vacuum, SqliteCleaningTask::WalCheckpointTruncate])
            .run()
            .with_context(|| "prune-certificates: database vacuum error")?;
        println!(
            "Database size: {size_before} MiB before, {} MiB after",
            Self::database_size_in_mib(connection)?
        );

        Ok(())
    }

    fn database_size_in_mib(connection: &SqliteConnection) -> StdResult<i64> {
        let size: i64 = connection.query_single_cell(
            "select page_count * page_size from pragma_page_count(), pragma_page_size()",
            &[],
        )?;

        Ok(size / (1024 * 1024))
    }

    pub fn extract_config(command_path: String) -> HashMap<String, StructDoc> {
        HashMap::from([(
            command_path,
            PruneCertificatesCommandConfiguration::extract(),
        )])
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mithril_common::{
        crypto_helper::GenesisEd25519Signer, temp_dir_create,
        test::builder::CertificateChainBuilder,
    };

    use crate::database::{
        query::GetCertificateRecordQuery,
        record::CertificateRecord,
        test_helper::{insert_certificate_records, main_db_file_connection},
    };
    use crate::test::TestLogger;

    use super::super::{ToolsCommand, ToolsSubCommand};
    use super::*;

    const TOTAL_CERTIFICATES: usize = 14;
    const PRUNABLE_CERTIFICATES: usize = 2;

    fn parse(args: &[&str]) -> Result<PruneCertificatesCommand, clap::Error> {
        let base_args = ["tools", "prune-certificates"];
        ToolsCommand::try_parse_from(base_args.iter().chain(args)).map(|cmd| match cmd.subcommand {
            ToolsSubCommand::PruneCertificates(cmd) => cmd,
            other => panic!("unexpected subcommand: {other:?}"),
        })
    }

    async fn execute(stores_directory: &Path, dry_run: bool) -> StdResult<()> {
        let genesis_verifier =
            GenesisEd25519Signer::create_deterministic_signer().create_verifier();
        let genesis_verification_key =
            genesis_verifier.to_verification_key().to_json_hex().unwrap();
        execute_with_genesis_key(stores_directory, dry_run, &genesis_verification_key).await
    }

    async fn execute_with_genesis_key(
        stores_directory: &Path,
        dry_run: bool,
        genesis_verification_key: &str,
    ) -> StdResult<()> {
        let config_builder = config::Config::builder()
            .set_override("genesis_verification_key", genesis_verification_key)
            .unwrap();
        PruneCertificatesCommand {
            data_stores_directory: Some(stores_directory.to_path_buf()),
            retention: 3,
            dry_run,
        }
        .execute(TestLogger::stdout(), config_builder)
        .await
    }

    fn database_path(stores_directory: &Path) -> PathBuf {
        stores_directory.join("aggregator.sqlite3")
    }

    /// Create a database with a valid certificate chain: a genesis certificate in the epoch 1, then
    /// 3 certificates in each epoch from 2 to 5, and only one in the epoch 6.
    ///
    /// With a retention of 3 epochs, only the non-master certificates of the epoch 2 are prunable.
    ///
    /// Building a chain is slow, so it is kept as small as possible.
    fn create_database(stores_directory: &Path) {
        let certificates = CertificateChainBuilder::new()
            .with_total_certificates(TOTAL_CERTIFICATES as u64)
            .with_certificates_per_epoch(3)
            .with_total_signers_per_epoch_processor(&|_| 1)
            .build()
            .reversed_chain()
            .into_iter()
            .map(|certificate| CertificateRecord::try_from(certificate).unwrap())
            .collect();

        let connection = main_db_file_connection(&database_path(stores_directory)).unwrap();
        insert_certificate_records(&connection, certificates);
    }

    fn count_certificates(stores_directory: &Path) -> usize {
        main_db_file_connection(&database_path(stores_directory))
            .unwrap()
            .fetch(GetCertificateRecordQuery::all())
            .unwrap()
            .count()
    }

    fn database_file_size(stores_directory: &Path) -> u64 {
        database_path(stores_directory).metadata().unwrap().len()
    }

    #[test]
    fn stores_directory_argument_is_optional_and_overrides_the_configuration() {
        fn configured_stores_directory(args: &[&str]) -> String {
            config::Config::builder()
                .set_default("data_stores_directory", "from_config")
                .unwrap()
                .add_source(parse(args).unwrap())
                .build()
                .unwrap()
                .get_string("data_stores_directory")
                .unwrap()
        }

        assert_eq!("from_config", configured_stores_directory(&[]));
        assert_eq!(
            "from_cli",
            configured_stores_directory(&["--stores-directory", "from_cli"])
        );
    }

    #[test]
    fn by_default_prune_with_a_retention_of_five_epochs() {
        let cmd = parse(&[]).unwrap();

        assert_eq!(None, cmd.data_stores_directory);
        assert_eq!(5, cmd.retention);
        assert!(!cmd.dry_run);
    }

    #[test]
    fn parse_dry_run_and_retention() {
        let cmd = parse(&["--dry-run", "--retention", "3"]).unwrap();

        assert_eq!(3, cmd.retention);
        assert!(cmd.dry_run);
    }

    #[test]
    fn reject_a_retention_below_three_epochs() {
        let error = parse(&["--retention", "2"]).unwrap_err();

        assert_eq!(clap::error::ErrorKind::ValueValidation, error.kind());
    }

    #[tokio::test]
    async fn dry_run_does_not_prune_anything() {
        let stores_directory = temp_dir_create!();
        create_database(&stores_directory);

        execute(&stores_directory, true).await.unwrap();

        assert_eq!(TOTAL_CERTIFICATES, count_certificates(&stores_directory));
    }

    #[tokio::test]
    async fn prune_old_certificates_and_shrink_the_database_file() {
        let stores_directory = temp_dir_create!();
        create_database(&stores_directory);
        let size_before = database_file_size(&stores_directory);

        execute(&stores_directory, false).await.unwrap();

        let size_after = database_file_size(&stores_directory);
        assert_eq!(
            TOTAL_CERTIFICATES - PRUNABLE_CERTIFICATES,
            count_certificates(&stores_directory)
        );
        assert!(
            size_after < size_before,
            "database should shrink: {size_before} -> {size_after}"
        );
    }

    #[tokio::test]
    async fn do_nothing_if_the_database_has_no_certificate() {
        let stores_directory = temp_dir_create!();
        main_db_file_connection(&database_path(&stores_directory)).unwrap();

        execute(&stores_directory, true).await.unwrap();
        execute(&stores_directory, false).await.unwrap();
    }

    #[tokio::test]
    async fn fail_without_creating_the_database_if_it_does_not_exist() {
        let stores_directory = temp_dir_create!().join("missing");

        for dry_run in [true, false] {
            let error = execute(&stores_directory, dry_run).await.unwrap_err();

            assert!(
                format!("{error:?}")
                    .contains(&database_path(&stores_directory).display().to_string()),
                "unexpected error: {error:?}"
            );
            assert!(!stores_directory.exists());
        }
    }

    #[tokio::test]
    async fn fail_without_vacuuming_if_the_certificate_chain_is_invalid_after_pruning() {
        let stores_directory = temp_dir_create!();
        create_database(&stores_directory);
        main_db_file_connection(&database_path(&stores_directory))
            .unwrap()
            .execute("update certificate set network = 'tampered' where epoch = 4")
            .unwrap();
        let size_before = database_file_size(&stores_directory);

        let error = execute(&stores_directory, false).await.unwrap_err();

        assert!(
            error.to_string().contains("restore the database from its backup"),
            "unexpected error: {error:?}"
        );
        assert_eq!(size_before, database_file_size(&stores_directory));
    }

    #[tokio::test]
    async fn fail_before_reading_the_certificates_if_the_genesis_verification_key_is_invalid() {
        let stores_directory = temp_dir_create!();
        main_db_file_connection(&database_path(&stores_directory)).unwrap();

        let error = execute_with_genesis_key(&stores_directory, false, "invalid")
            .await
            .unwrap_err();

        assert!(
            format!("{error:?}").contains("genesis verification key"),
            "unexpected error: {error:?}"
        );
    }
}
