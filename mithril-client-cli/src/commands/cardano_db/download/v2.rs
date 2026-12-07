use anyhow::Context;
use slog::{Logger, warn};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
};

use mithril_client::{
    CardanoDatabaseSnapshot, MithrilResult,
    cardano_database_client::{
        CLEAN_FILE_NAME, CardanoDatabaseClient, DownloadUnpackOptions, ImmutableFileRange,
        IpfsShare,
    },
    common::{ImmutableFileNumber, Percentage, SignedEntityTypeDiscriminants},
};

use crate::{
    CommandContext,
    commands::cardano_db::{
        download::{DB_DIRECTORY_NAME, cleanup},
        shared_steps::{self, ComputeCardanoDatabaseMessageOptions},
    },
    utils::{
        CardanoDbDownloadChecker, CardanoDbUtils, ExpanderUtils, IndicatifFeedbackReceiver,
        ManagedKuboNode, ProgressOutputType, ProgressPrinter, ReqwestGitHubApiClient,
        print_simple_warning,
    },
};

const DISK_SPACE_SAFETY_MARGIN_RATIO: f64 = 0.1;

struct RestorationOptions {
    db_dir: PathBuf,
    immutable_file_range: ImmutableFileRange,
    download_unpack_options: DownloadUnpackOptions,
    disk_space_safety_margin_ratio: f64,
}

#[derive(Debug, Clone)]
pub(super) struct PreparedCardanoDbV2Download {
    pub(super) hash: String,
    pub(super) download_dir: String,
    pub(super) start: Option<ImmutableFileNumber>,
    pub(super) end: Option<ImmutableFileNumber>,
    pub(super) include_ancillary: bool,
    pub(super) ancillary_verification_key: Option<String>,
    pub(super) ipfs_rpc_url: Option<String>,
    pub(super) ipfs_rpc_auth_token: Option<String>,
    pub(super) ipfs_managed_node: bool,
    pub(super) ipfs_share: Option<Percentage>,
    pub(super) allow_override: bool,
}

impl PreparedCardanoDbV2Download {
    pub async fn execute(&self, context: &CommandContext) -> MithrilResult<()> {
        if self.ipfs_rpc_url.is_some() {
            context
                .require_unstable("cardano-db download --ipfs-rpc-url <url>", None)
                .with_context(|| {
                    "IPFS download requested with `--ipfs-rpc-url` or the `IPFS_RPC_URL` environment variable"
                })?;
        }

        if self.ipfs_managed_node {
            context
                .require_unstable("cardano-db download --ipfs-managed-node", None)
                .with_context(|| {
                    "IPFS managed node requested with `--ipfs-managed-node` or the `IPFS_MANAGED_NODE` environment variable"
                })?;
        }

        if self.ipfs_share.is_some() {
            context.require_unstable(
                "cardano-db download --ipfs-rpc-url <url> --ipfs-share <share>",
                None,
            )?;

            if self.ipfs_rpc_url.is_none() && !self.ipfs_managed_node {
                print_simple_warning(
                    "`--ipfs-share` is ignored because neither `--ipfs-rpc-url` nor `--ipfs-managed-node` is set.",
                    context.is_json_output_enabled(),
                );
            }
        }

        if self.ipfs_rpc_auth_token.is_some() {
            context.require_unstable(
                "cardano-db download --ipfs-rpc-url <url> --ipfs-rpc-auth-token <token>",
                None,
            )?;

            if self.ipfs_rpc_url.is_none() {
                print_simple_warning(
                    "`--ipfs-rpc-auth-token` is ignored because `--ipfs-rpc-url` is not set.",
                    context.is_json_output_enabled(),
                );
            } else if self.ipfs_rpc_url_contains_credentials() {
                print_simple_warning(
                    "`--ipfs-rpc-auth-token` is ignored because `--ipfs-rpc-url` contains credentials, which take precedence.",
                    context.is_json_output_enabled(),
                );
            }
        }

        let progress_output_type = if context.is_json_output_enabled() {
            ProgressOutputType::JsonReporter
        } else {
            ProgressOutputType::Tty
        };
        let progress_printer = ProgressPrinter::new(progress_output_type, 7);

        let managed_ipfs_node = self.start_managed_ipfs_node(&progress_printer).await?;
        let (ipfs_rpc_url, ipfs_rpc_auth_token) = match &managed_ipfs_node {
            Some(node) => (
                Some(node.rpc_url().to_string()),
                Some(node.rpc_auth_token().to_string()),
            ),
            None => (self.ipfs_rpc_url.clone(), self.ipfs_rpc_auth_token.clone()),
        };

        let download_result = self
            .download(
                context,
                &progress_printer,
                progress_output_type,
                ipfs_rpc_url,
                ipfs_rpc_auth_token,
            )
            .await;

        if let Some(node) = managed_ipfs_node
            && let Err(error) = node.stop().await
        {
            print_simple_warning(
                &format!("Failed to stop the managed IPFS node: {error:#}"),
                context.is_json_output_enabled(),
            );
        }

        download_result
    }

    async fn download(
        &self,
        context: &CommandContext,
        progress_printer: &ProgressPrinter,
        progress_output_type: ProgressOutputType,
        ipfs_rpc_url: Option<String>,
        ipfs_rpc_auth_token: Option<String>,
    ) -> MithrilResult<()> {
        let ipfs_share = self.ipfs_share.map(IpfsShare::Custom).unwrap_or_default();

        let restoration_options = RestorationOptions {
            db_dir: Path::new(&self.download_dir).join(DB_DIRECTORY_NAME),
            immutable_file_range: shared_steps::immutable_file_range(self.start, self.end),
            download_unpack_options: DownloadUnpackOptions {
                allow_override: self.allow_override,
                include_ancillary: self.include_ancillary,
                ..DownloadUnpackOptions::default()
            },
            disk_space_safety_margin_ratio: DISK_SPACE_SAFETY_MARGIN_RATIO,
        };

        let client = context
            .setup_mithril_client_builder()?
            .with_capabilities(SignedEntityTypeDiscriminants::CardanoDatabase.into())
            .add_feedback_receiver(Arc::new(IndicatifFeedbackReceiver::new(
                progress_output_type,
                context.logger().clone(),
            )))
            .set_ancillary_verification_key(self.ancillary_verification_key.clone())
            .with_ipfs_rpc_url(ipfs_rpc_url)
            .with_ipfs_rpc_auth_token(ipfs_rpc_auth_token)
            .build()?;

        let get_list_of_artifact_ids = || async {
            let cardano_db_snapshots = client.cardano_database_v2().list().await.with_context(
                || "Can not get the list of artifacts while retrieving the latest cardano db hash",
            )?;

            Ok(cardano_db_snapshots
                .iter()
                .map(|cardano_db| cardano_db.hash.to_owned())
                .collect::<Vec<String>>())
        };

        let cardano_db_message = client
            .cardano_database_v2()
            .get(
                &ExpanderUtils::expand_eventual_id_alias(&self.hash, get_list_of_artifact_ids())
                    .await?,
            )
            .await?
            .with_context(|| format!("Can not get the cardano db for hash: '{}'", self.hash))?;

        CardanoDbUtils::check_node_start_command_values(
            &cardano_db_message.network,
            &cardano_db_message.cardano_node_version,
        )
        .with_context(|| {
            format!(
                "Cardano db snapshot with hash '{}' can not be downloaded",
                cardano_db_message.hash
            )
        })?;

        Self::check_local_disk_info(
            1,
            progress_printer,
            &restoration_options,
            &cardano_db_message,
            self.allow_override,
        )?;

        let certificate = shared_steps::fetch_certificate_and_verifying_chain(
            2,
            progress_printer,
            &client,
            &cardano_db_message.certificate_hash,
        )
        .await?;
        shared_steps::check_certificate_certifies_snapshot(&certificate, &cardano_db_message)?;

        let verified_digests = shared_steps::download_and_verify_digests(
            3,
            progress_printer,
            &client,
            &certificate,
            &cardano_db_message,
        )
        .await
        .with_context(|| {
            format!(
                "Can not download and verify digests file for cardano db snapshot with hash: '{}'",
                self.hash
            )
        })?;

        Self::download_and_unpack_cardano_database_snapshot(
            context.logger(),
            4,
            progress_printer,
            client.cardano_database_v2(),
            &cardano_db_message,
            &restoration_options,
            ipfs_share,
        )
        .await
        .with_context(|| {
            format!(
                "Can not download and unpack cardano db snapshot for hash: '{}'",
                self.hash
            )
        })?;

        let options = ComputeCardanoDatabaseMessageOptions {
            db_dir: restoration_options.db_dir.clone(),
            immutable_file_range: restoration_options.immutable_file_range,
            allow_missing: false,
        };

        let verification_result = shared_steps::verify_cardano_database(
            5,
            progress_printer,
            &client,
            &certificate,
            &cardano_db_message,
            &options,
            &verified_digests,
        )
        .await;
        let merkle_proof = self.remove_download_rejected_by_verification(
            context.logger(),
            verification_result,
            &restoration_options.db_dir,
            &options.immutable_file_range,
            cardano_db_message.beacon.immutable_file_number,
            &restoration_options.download_unpack_options,
        )?;

        let message = shared_steps::compute_cardano_db_snapshot_message(
            6,
            progress_printer,
            &certificate,
            &merkle_proof,
        )
        .await?;

        shared_steps::verify_message_matches_certificate(
            context.logger(),
            7,
            progress_printer,
            &certificate,
            &message,
            &cardano_db_message,
            &restoration_options.db_dir,
        )
        .await?;

        shared_steps::log_download_information(
            &restoration_options.db_dir,
            &cardano_db_message.hash,
            &cardano_db_message.network,
            &cardano_db_message.cardano_node_version,
            context.is_json_output_enabled(),
            restoration_options.download_unpack_options.include_ancillary,
        )?;

        Ok(())
    }

    /// Hand over the result of the verification, after removing what the download wrote when
    /// the verification rejected it.
    fn remove_download_rejected_by_verification<T>(
        &self,
        logger: &Logger,
        verification_result: MithrilResult<T>,
        db_dir: &Path,
        immutable_file_range: &ImmutableFileRange,
        last_immutable_file_number: ImmutableFileNumber,
        download_unpack_options: &DownloadUnpackOptions,
    ) -> MithrilResult<T> {
        verification_result.map_err(|error| {
            cleanup::remove_rejected_download(
                logger,
                &error,
                db_dir,
                immutable_file_range,
                last_immutable_file_number,
                download_unpack_options,
            );

            error.context(format!(
                "Can not verify cardano database for hash: '{}'",
                self.hash
            ))
        })
    }

    /// Whether the IPFS RPC URL contains credentials, which take precedence over the IPFS RPC
    /// authentication token
    fn ipfs_rpc_url_contains_credentials(&self) -> bool {
        self.ipfs_rpc_url
            .as_deref()
            .and_then(|url| reqwest::Url::parse(url).ok())
            .is_some_and(|url| !url.username().is_empty() || url.password().is_some())
    }

    async fn start_managed_ipfs_node(
        &self,
        progress_printer: &ProgressPrinter,
    ) -> MithrilResult<Option<ManagedKuboNode>> {
        if self.ipfs_managed_node {
            progress_printer.print_message("Starting the managed IPFS node…")?;
            let node = ManagedKuboNode::download_and_start(
                &ManagedKuboNode::default_parent_dir(),
                ReqwestGitHubApiClient::token_from_env(),
            )
            .await
            .with_context(|| "Can not start the managed IPFS node")?;
            Ok(Some(node))
        } else {
            Ok(None)
        }
    }

    fn compute_total_immutables_restored_size(
        cardano_db: &CardanoDatabaseSnapshot,
        restoration_options: &RestorationOptions,
    ) -> u64 {
        let total_immutables_restored = restoration_options
            .immutable_file_range
            .length(cardano_db.beacon.immutable_file_number);

        total_immutables_restored.saturating_mul(cardano_db.immutables.average_size_uncompressed)
    }

    fn add_safety_margin(size: u64, margin_ratio: f64) -> u64 {
        (size as f64 * (1.0 + margin_ratio)) as u64
    }

    fn compute_required_disk_space_for_snapshot(
        cardano_db: &CardanoDatabaseSnapshot,
        restoration_options: &RestorationOptions,
    ) -> u64 {
        if restoration_options.immutable_file_range == ImmutableFileRange::Full {
            cardano_db.total_db_size_uncompressed
        } else {
            let total_immutables_restored_size =
                Self::compute_total_immutables_restored_size(cardano_db, restoration_options);

            let mut total_size =
                total_immutables_restored_size.saturating_add(cardano_db.digests.size_uncompressed);
            if restoration_options.download_unpack_options.include_ancillary {
                total_size = total_size.saturating_add(cardano_db.ancillary.size_uncompressed);
            }

            Self::add_safety_margin(
                total_size,
                restoration_options.disk_space_safety_margin_ratio,
            )
        }
    }

    fn check_local_disk_info(
        step_number: u16,
        progress_printer: &ProgressPrinter,
        restoration_options: &RestorationOptions,
        cardano_db: &CardanoDatabaseSnapshot,
        allow_override: bool,
    ) -> MithrilResult<()> {
        progress_printer.report_step(step_number, "Checking local disk info…")?;

        CardanoDbDownloadChecker::ensure_dir_exist(&restoration_options.db_dir)?;
        if let Err(e) = CardanoDbDownloadChecker::check_prerequisites_for_uncompressed_data(
            &restoration_options.db_dir,
            Self::compute_required_disk_space_for_snapshot(cardano_db, restoration_options),
            allow_override,
        ) {
            progress_printer
                .report_step(step_number, &CardanoDbUtils::check_disk_space_error(e)?)?;
        }

        Ok(())
    }

    async fn download_and_unpack_cardano_database_snapshot(
        logger: &Logger,
        step_number: u16,
        progress_printer: &ProgressPrinter,
        client: Arc<CardanoDatabaseClient>,
        cardano_database_snapshot: &CardanoDatabaseSnapshot,
        restoration_options: &RestorationOptions,
        ipfs_share: IpfsShare,
    ) -> MithrilResult<()> {
        progress_printer.report_step(
            step_number,
            "Downloading and unpacking the cardano db snapshot",
        )?;
        client
            .download_unpack_with_ipfs_control(
                cardano_database_snapshot,
                &restoration_options.immutable_file_range,
                &restoration_options.db_dir,
                restoration_options.download_unpack_options,
                ipfs_share,
            )
            .await?;

        // The cardano db snapshot download does not fail if the statistic call fails.
        // It would be nice to implement tests to verify the behavior of `add_statistics`
        let full_restoration = restoration_options.immutable_file_range == ImmutableFileRange::Full;
        let include_ancillary = restoration_options.download_unpack_options.include_ancillary;
        let number_of_immutable_files_restored = restoration_options
            .immutable_file_range
            .length(cardano_database_snapshot.beacon.immutable_file_number);
        if let Err(e) = client
            .add_statistics(
                full_restoration,
                include_ancillary,
                number_of_immutable_files_restored,
            )
            .await
        {
            warn!(
                logger, "Could not increment cardano db snapshot download statistics";
                "error" => ?e
            );
        }

        // Append 'clean' file to speedup node bootstrap
        if let Err(error) = File::create(restoration_options.db_dir.join(CLEAN_FILE_NAME)) {
            warn!(
                logger, "Could not create clean shutdown marker file in directory '{}'", restoration_options.db_dir.display();
                "error" => error.to_string()
            );
        };

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use mithril_client::cardano_database_client::{
        CardanoDatabaseVerificationError, IMMUTABLE_DIR, ImmutableVerificationResult,
        immutable_trio_names,
    };
    use mithril_client::common::test::Dummy;
    use mithril_client::common::{AncillaryMessagePart, DigestsMessagePart, ImmutablesMessagePart};
    use mithril_common::test::TempDir;

    use crate::ConfigParameters;

    use super::*;

    fn dummy_prepared_command() -> PreparedCardanoDbV2Download {
        PreparedCardanoDbV2Download {
            hash: "whatever_hash".to_string(),
            download_dir: "whatever_dir".to_string(),
            start: None,
            end: None,
            include_ancillary: false,
            ancillary_verification_key: None,
            ipfs_rpc_url: None,
            ipfs_rpc_auth_token: None,
            ipfs_managed_node: false,
            ipfs_share: None,
            allow_override: false,
        }
    }

    fn downloaded_database_dir(name: &str) -> PathBuf {
        let db_dir = TempDir::create("client-cli", name).join(DB_DIRECTORY_NAME);
        let immutable_dir = db_dir.join(IMMUTABLE_DIR);
        std::fs::create_dir_all(&immutable_dir).unwrap();
        for file_name in (0..=1).flat_map(immutable_trio_names) {
            File::create(immutable_dir.join(file_name)).unwrap();
        }
        File::create(db_dir.join(CLEAN_FILE_NAME)).unwrap();

        db_dir
    }

    fn rejection() -> anyhow::Error {
        anyhow::Error::from(
            CardanoDatabaseVerificationError::ImmutableFilesVerification(
                ImmutableVerificationResult {
                    immutables_dir: PathBuf::new(),
                    missing: vec![],
                    tampered: vec!["00001.chunk".to_string()],
                    non_verifiable: vec![],
                },
            ),
        )
    }

    fn discard_logger() -> Logger {
        Logger::root(slog::Discard, slog::o!())
    }

    #[test]
    fn remove_download_rejected_by_verification_removes_the_download_on_a_rejection() {
        let db_dir = downloaded_database_dir(
            "remove_download_rejected_by_verification_removes_the_download_on_a_rejection",
        );

        let error = dummy_prepared_command()
            .remove_download_rejected_by_verification::<()>(
                &discard_logger(),
                Err(rejection()),
                &db_dir,
                &ImmutableFileRange::Full,
                1,
                &DownloadUnpackOptions::default(),
            )
            .expect_err("the rejection must be handed over");

        assert!(error.downcast_ref::<CardanoDatabaseVerificationError>().is_some());
        assert!(!db_dir.exists(), "nothing of the download must remain");
    }

    #[test]
    fn remove_download_rejected_by_verification_keeps_the_download_on_another_error() {
        let db_dir = downloaded_database_dir(
            "remove_download_rejected_by_verification_keeps_the_download_on_another_error",
        );

        dummy_prepared_command()
            .remove_download_rejected_by_verification::<()>(
                &discard_logger(),
                Err(anyhow::anyhow!("the verification could not run")),
                &db_dir,
                &ImmutableFileRange::Full,
                1,
                &DownloadUnpackOptions::default(),
            )
            .expect_err("the error must be handed over");

        assert!(db_dir.join(CLEAN_FILE_NAME).exists());
        assert_eq!(
            std::fs::read_dir(db_dir.join(IMMUTABLE_DIR)).unwrap().count(),
            6
        );
    }

    #[test]
    fn remove_download_rejected_by_verification_keeps_the_download_when_it_is_verified() {
        let db_dir = downloaded_database_dir(
            "remove_download_rejected_by_verification_keeps_the_download_when_it_is_verified",
        );

        let verified = dummy_prepared_command()
            .remove_download_rejected_by_verification(
                &discard_logger(),
                Ok("merkle proof"),
                &db_dir,
                &ImmutableFileRange::Full,
                1,
                &DownloadUnpackOptions::default(),
            )
            .expect("the verification result must be handed over");

        assert_eq!(verified, "merkle proof");
        assert!(db_dir.join(CLEAN_FILE_NAME).exists());
        assert_eq!(
            std::fs::read_dir(db_dir.join(IMMUTABLE_DIR)).unwrap().count(),
            6
        );
    }

    fn context_without_unstable() -> CommandContext {
        let unstable_enabled = false;
        CommandContext::new(
            ConfigParameters::default(),
            unstable_enabled,
            true,
            Logger::root(slog::Discard, slog::o!()),
        )
    }

    #[tokio::test]
    async fn ipfs_share_requires_unstable() {
        let prepared_command = PreparedCardanoDbV2Download {
            ipfs_share: Some(Percentage::new(42)),
            ..dummy_prepared_command()
        };

        let error = prepared_command
            .execute(&context_without_unstable())
            .await
            .unwrap_err();

        assert!(
            error.to_string().contains("--ipfs-share"),
            "Expected error to mention '--ipfs-share', got: {error}"
        );
    }

    #[tokio::test]
    async fn ipfs_rpc_auth_token_requires_unstable() {
        let prepared_command = PreparedCardanoDbV2Download {
            ipfs_rpc_url: None,
            ipfs_rpc_auth_token: Some("my-token".to_string()),
            ..dummy_prepared_command()
        };
        let unstable_enabled = false;
        let context = CommandContext::new(
            ConfigParameters::default(),
            unstable_enabled,
            true,
            Logger::root(slog::Discard, slog::o!()),
        );

        let error = prepared_command.execute(&context).await.unwrap_err();

        assert!(
            error.to_string().contains("--ipfs-rpc-auth-token"),
            "Expected error to mention '--ipfs-rpc-auth-token', got: {error}"
        );
    }

    #[test]
    fn ipfs_rpc_url_contains_credentials_when_it_has_a_username_or_a_password() {
        let prepared_command = |ipfs_rpc_url: Option<&str>| PreparedCardanoDbV2Download {
            ipfs_rpc_url: ipfs_rpc_url.map(str::to_string),
            ipfs_rpc_auth_token: Some("my-token".to_string()),
            ..dummy_prepared_command()
        };

        for ipfs_rpc_url in [
            "http://user:password@127.0.0.1:5001/",
            "http://user@127.0.0.1:5001/",
            "http://:password@127.0.0.1:5001/",
        ] {
            assert!(
                prepared_command(Some(ipfs_rpc_url)).ipfs_rpc_url_contains_credentials(),
                "'{ipfs_rpc_url}' should be detected as containing credentials"
            );
        }
        assert!(
            !prepared_command(Some("http://127.0.0.1:5001/")).ipfs_rpc_url_contains_credentials()
        );
        assert!(!prepared_command(None).ipfs_rpc_url_contains_credentials());
    }

    #[tokio::test]
    async fn ipfs_managed_node_requires_unstable() {
        let prepared_command = PreparedCardanoDbV2Download {
            ipfs_managed_node: true,
            ..dummy_prepared_command()
        };

        let error = prepared_command
            .execute(&context_without_unstable())
            .await
            .unwrap_err();

        assert!(
            format!("{error:?}").contains("--ipfs-managed-node"),
            "Expected error to mention '--ipfs-managed-node', got: {error:?}"
        );
    }

    #[test]
    fn compute_required_disk_space_for_snapshot_when_full_restoration() {
        let cardano_db_snapshot = CardanoDatabaseSnapshot {
            total_db_size_uncompressed: 123,
            ..CardanoDatabaseSnapshot::dummy()
        };
        let restoration_options = RestorationOptions {
            immutable_file_range: ImmutableFileRange::Full,
            db_dir: PathBuf::from("db_dir"),
            download_unpack_options: DownloadUnpackOptions::default(),
            disk_space_safety_margin_ratio: 0.0,
        };

        let required_size = PreparedCardanoDbV2Download::compute_required_disk_space_for_snapshot(
            &cardano_db_snapshot,
            &restoration_options,
        );

        assert_eq!(required_size, 123);
    }

    #[test]
    fn compute_required_disk_space_for_snapshot_when_partial_restoration_and_no_ancillary_files() {
        let cardano_db_snapshot = CardanoDatabaseSnapshot {
            digests: DigestsMessagePart {
                size_uncompressed: 50,
                locations: vec![],
            },
            immutables: ImmutablesMessagePart {
                average_size_uncompressed: 100,
                locations: vec![],
            },
            ancillary: AncillaryMessagePart {
                size_uncompressed: 300,
                locations: vec![],
            },
            ..CardanoDatabaseSnapshot::dummy()
        };
        let restoration_options = RestorationOptions {
            immutable_file_range: ImmutableFileRange::Range(10, 19),
            db_dir: PathBuf::from("db_dir"),
            download_unpack_options: DownloadUnpackOptions {
                include_ancillary: false,
                ..DownloadUnpackOptions::default()
            },
            disk_space_safety_margin_ratio: 0.0,
        };

        let required_size = PreparedCardanoDbV2Download::compute_required_disk_space_for_snapshot(
            &cardano_db_snapshot,
            &restoration_options,
        );

        let digest_size = cardano_db_snapshot.digests.size_uncompressed;
        let average_size_uncompressed_immutable =
            cardano_db_snapshot.immutables.average_size_uncompressed;

        let expected_size = digest_size + 10 * average_size_uncompressed_immutable;
        assert_eq!(required_size, expected_size);
    }

    #[test]
    fn compute_required_disk_space_for_snapshot_when_partial_restoration_and_ancillary_files() {
        let cardano_db_snapshot = CardanoDatabaseSnapshot {
            digests: DigestsMessagePart {
                size_uncompressed: 50,
                locations: vec![],
            },
            immutables: ImmutablesMessagePart {
                average_size_uncompressed: 100,
                locations: vec![],
            },
            ancillary: AncillaryMessagePart {
                size_uncompressed: 300,
                locations: vec![],
            },
            ..CardanoDatabaseSnapshot::dummy()
        };
        let restoration_options = RestorationOptions {
            immutable_file_range: ImmutableFileRange::Range(10, 19),
            db_dir: PathBuf::from("db_dir"),
            download_unpack_options: DownloadUnpackOptions {
                include_ancillary: true,
                ..DownloadUnpackOptions::default()
            },
            disk_space_safety_margin_ratio: 0.0,
        };

        let required_size = PreparedCardanoDbV2Download::compute_required_disk_space_for_snapshot(
            &cardano_db_snapshot,
            &restoration_options,
        );

        let digest_size = cardano_db_snapshot.digests.size_uncompressed;
        let average_size_uncompressed_immutable =
            cardano_db_snapshot.immutables.average_size_uncompressed;
        let ancillary_size = cardano_db_snapshot.ancillary.size_uncompressed;

        let expected_size = digest_size + 10 * average_size_uncompressed_immutable + ancillary_size;
        assert_eq!(required_size, expected_size);
    }

    #[test]
    fn add_safety_margin_apply_margin_with_ratio() {
        assert_eq!(
            PreparedCardanoDbV2Download::add_safety_margin(100, 0.1),
            110
        );
        assert_eq!(
            PreparedCardanoDbV2Download::add_safety_margin(100, 0.5),
            150
        );
        assert_eq!(
            PreparedCardanoDbV2Download::add_safety_margin(100, 1.5),
            250
        );

        assert_eq!(PreparedCardanoDbV2Download::add_safety_margin(0, 0.1), 0);

        assert_eq!(
            PreparedCardanoDbV2Download::add_safety_margin(100, 0.0),
            100
        );
    }
}
