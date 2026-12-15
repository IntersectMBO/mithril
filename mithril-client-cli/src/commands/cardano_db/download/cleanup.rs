use slog::{Logger, debug, warn};
use std::io;
use std::iter;
use std::path::Path;

use mithril_client::{
    cardano_database_client::{
        CLEAN_FILE_NAME, CardanoDatabaseVerificationError, DownloadUnpackOptions, IMMUTABLE_DIR,
        ImmutableFileRange, LEDGER_DIR, PROTOCOL_MAGIC_ID_FILENAME, immutable_trio_names,
    },
    common::ImmutableFileNumber,
};

/// Remove what a download rejected by the verification wrote in the database directory.
///
/// A rejection incriminates the downloaded content:
/// - tampered, missing or non verifiable immutable files
/// - a Merkle proof that does not hold
///
/// Any other verification error is local (an I/O error, an invalid range): the files are kept so
/// that the verification can run again.
///
/// On a rejection, the removal covers:
/// - the restored immutable files of the range
/// - the clean shutdown marker
/// - the ancillary trio, when ancillary files were included
/// - the network magic file and the ledger directory (ancillary files included), only without
///   override since the download created them (a Cardano node refuses a database directory that
///   is not empty and has no network magic file)
/// - the directories left empty
pub(super) fn remove_rejected_download(
    logger: &Logger,
    error: &anyhow::Error,
    db_dir: &Path,
    immutable_file_range: &ImmutableFileRange,
    last_immutable_file_number: ImmutableFileNumber,
    download_unpack_options: &DownloadUnpackOptions,
) {
    if !is_rejection(error) {
        return;
    }
    let immutable_file_number_range = match immutable_file_range
        .to_range_inclusive(last_immutable_file_number)
    {
        Ok(range) => range,
        Err(range_error) => {
            warn!(
                logger, "Could not resolve the restored immutable file range, the rejected download is kept in '{}'", db_dir.display();
                "error" => ?range_error
            );
            return;
        }
    };

    debug!(
        logger,
        "Verification rejected the download, removing the restored files from '{}'",
        db_dir.display()
    );
    remove_restored_immutable_files(logger, db_dir, immutable_file_number_range);
    remove_file_if_present(logger, &db_dir.join(CLEAN_FILE_NAME));
    if !download_unpack_options.allow_override {
        remove_file_if_present(logger, &db_dir.join(PROTOCOL_MAGIC_ID_FILENAME));
    }
    if download_unpack_options.include_ancillary {
        let ancillary_immutable_file_number = last_immutable_file_number.saturating_add(1);
        remove_restored_immutable_files(
            logger,
            db_dir,
            iter::once(ancillary_immutable_file_number),
        );
        if !download_unpack_options.allow_override {
            remove_directory_if_present(logger, &db_dir.join(LEDGER_DIR));
        }
    }
    remove_directory_if_empty(logger, &db_dir.join(IMMUTABLE_DIR));
    remove_directory_if_empty(logger, db_dir);
}

/// Tell if the verification error incriminates the downloaded content.
fn is_rejection(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<CardanoDatabaseVerificationError>(),
        Some(
            CardanoDatabaseVerificationError::ImmutableFilesVerification(_)
                | CardanoDatabaseVerificationError::MerkleProofVerification(_)
        )
    )
}

/// Remove the immutable file trios of the given numbers from the database directory.
fn remove_restored_immutable_files(
    logger: &Logger,
    db_dir: &Path,
    immutable_file_numbers: impl IntoIterator<Item = ImmutableFileNumber>,
) {
    let immutable_dir = db_dir.join(IMMUTABLE_DIR);
    for file_name in immutable_file_numbers.into_iter().flat_map(immutable_trio_names) {
        remove_file_if_present(logger, &immutable_dir.join(file_name));
    }
}

/// Remove a file, a missing file is not an error.
fn remove_file_if_present(logger: &Logger, file_path: &Path) {
    if let Err(error) = std::fs::remove_file(file_path)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!(
            logger, "Could not remove restored file '{}'", file_path.display();
            "error" => ?error
        );
    }
}

/// Remove a directory and its content, a missing directory is not an error.
fn remove_directory_if_present(logger: &Logger, directory_path: &Path) {
    if let Err(error) = std::fs::remove_dir_all(directory_path)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!(
            logger, "Could not remove restored directory '{}'", directory_path.display();
            "error" => ?error
        );
    }
}

/// Remove a directory only when it is empty, a missing directory is not an error.
fn remove_directory_if_empty(logger: &Logger, directory_path: &Path) {
    if let Err(error) = std::fs::remove_dir(directory_path)
        && !matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
        )
    {
        warn!(
            logger, "Could not remove emptied directory '{}'", directory_path.display();
            "error" => ?error
        );
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, anyhow};
    use indicatif::MultiProgress;
    use std::path::PathBuf;

    use mithril_client::cardano_database_client::ImmutableVerificationResult;
    use mithril_common::test::TempDir;

    use crate::utils::CardanoDbUtils;

    use super::*;

    #[test]
    fn remove_restored_immutable_files_removes_the_trios_of_the_range_only() {
        let db_dir = TempDir::create(
            "client-cli",
            "remove_restored_immutable_files_removes_the_trios_of_the_range_only",
        );
        let immutable_dir = db_dir.join("immutable");
        std::fs::create_dir_all(&immutable_dir).unwrap();
        for number in 1..=5 {
            for extension in ["chunk", "primary", "secondary"] {
                std::fs::File::create(immutable_dir.join(format!("{number:05}.{extension}")))
                    .unwrap();
            }
        }
        std::fs::File::create(immutable_dir.join("not-an-immutable")).unwrap();

        remove_restored_immutable_files(&discard_logger(), &db_dir, 2..=4);

        assert_eq!(
            file_names(&immutable_dir),
            vec![
                "00001.chunk",
                "00001.primary",
                "00001.secondary",
                "00005.chunk",
                "00005.primary",
                "00005.secondary",
                "not-an-immutable",
            ]
        );
    }

    #[test]
    fn remove_restored_immutable_files_keeps_removing_when_one_file_cannot_be_removed() {
        let db_dir = TempDir::create(
            "client-cli",
            "remove_restored_immutable_files_keeps_removing_when_one_file_cannot_be_removed",
        );
        let immutable_dir = db_dir.join("immutable");
        std::fs::create_dir_all(immutable_dir.join("00003.chunk")).unwrap();
        for name in ["00002.chunk", "00003.primary", "00004.secondary"] {
            std::fs::File::create(immutable_dir.join(name)).unwrap();
        }

        remove_restored_immutable_files(&discard_logger(), &db_dir, 2..=4);

        assert!(immutable_dir.join("00003.chunk").is_dir());
        assert!(!immutable_dir.join("00002.chunk").exists());
        assert!(!immutable_dir.join("00003.primary").exists());
        assert!(!immutable_dir.join("00004.secondary").exists());
    }

    fn downloaded_database_dir(name: &str, with_ancillary: bool) -> PathBuf {
        let db_dir = TempDir::create("client-cli", name);
        let immutable_dir = db_dir.join("immutable");
        std::fs::create_dir_all(&immutable_dir).unwrap();
        for number in 1..=5 {
            for extension in ["chunk", "primary", "secondary"] {
                std::fs::File::create(immutable_dir.join(format!("{number:05}.{extension}")))
                    .unwrap();
            }
        }
        std::fs::File::create(db_dir.join(CLEAN_FILE_NAME)).unwrap();
        std::fs::File::create(db_dir.join(PROTOCOL_MAGIC_ID_FILENAME)).unwrap();
        if with_ancillary {
            for extension in ["chunk", "primary", "secondary"] {
                std::fs::File::create(immutable_dir.join(format!("00006.{extension}"))).unwrap();
            }
            std::fs::create_dir_all(db_dir.join("ledger")).unwrap();
            std::fs::File::create(db_dir.join("ledger").join("snapshot")).unwrap();
        }

        db_dir
    }

    fn download_options(include_ancillary: bool, allow_override: bool) -> DownloadUnpackOptions {
        DownloadUnpackOptions {
            include_ancillary,
            allow_override,
            ..DownloadUnpackOptions::default()
        }
    }

    fn immutable_files_rejection() -> anyhow::Error {
        anyhow::Error::from(
            CardanoDatabaseVerificationError::ImmutableFilesVerification(
                ImmutableVerificationResult {
                    immutables_dir: PathBuf::new(),
                    missing: vec![],
                    tampered: vec!["00002.chunk".to_string()],
                    non_verifiable: vec![],
                },
            ),
        )
        .context("Can not verify the cardano database")
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    fn discard_logger() -> Logger {
        Logger::root(slog::Discard, slog::o!())
    }

    #[test]
    fn remove_rejected_download_removes_what_the_download_wrote_and_the_directory_left_empty() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_removes_what_the_download_wrote_and_the_directory_left_empty",
            false,
        );

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(1, 5),
            5,
            &download_options(false, false),
        );

        assert!(!db_dir.exists(), "nothing of the download must remain");
    }

    #[test]
    fn remove_rejected_download_removes_every_trio_from_the_first_immutable_file_with_the_full_range()
     {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_removes_every_trio_from_the_first_immutable_file_with_the_full_range",
            true,
        );
        for extension in ["chunk", "primary", "secondary"] {
            std::fs::File::create(db_dir.join("immutable").join(format!("00000.{extension}")))
                .unwrap();
        }

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Full,
            5,
            &download_options(true, false),
        );

        assert!(!db_dir.exists(), "nothing of the download must remain");
    }

    #[test]
    fn remove_rejected_download_removes_the_ancillary_files_created_by_the_download() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_removes_the_ancillary_files_created_by_the_download",
            true,
        );

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(1, 5),
            5,
            &download_options(true, false),
        );

        assert!(!db_dir.exists(), "nothing of the download must remain");
    }

    #[test]
    fn remove_rejected_download_keeps_a_volatile_directory_the_download_never_writes() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_a_volatile_directory_the_download_never_writes",
            true,
        );
        std::fs::create_dir_all(db_dir.join("volatile")).unwrap();
        std::fs::File::create(db_dir.join("volatile").join("blocks-0.dat")).unwrap();

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(1, 5),
            5,
            &download_options(true, false),
        );

        assert_eq!(file_names(&db_dir), vec!["volatile"]);
    }

    #[test]
    fn remove_rejected_download_keeps_the_next_trio_when_ancillary_files_were_not_included() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_the_next_trio_when_ancillary_files_were_not_included",
            true,
        );

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(2, 4),
            5,
            &download_options(false, true),
        );

        assert_eq!(
            file_names(&db_dir),
            vec!["immutable", "ledger", "protocolMagicId"]
        );
        assert_eq!(
            file_names(&db_dir.join("immutable")),
            vec![
                "00001.chunk",
                "00001.primary",
                "00001.secondary",
                "00005.chunk",
                "00005.primary",
                "00005.secondary",
                "00006.chunk",
                "00006.primary",
                "00006.secondary",
            ]
        );
    }

    #[test]
    fn remove_rejected_download_keeps_what_the_download_did_not_write() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_what_the_download_did_not_write",
            false,
        );
        std::fs::File::create(db_dir.join("user-notes.txt")).unwrap();
        std::fs::create_dir_all(db_dir.join("ledger")).unwrap();
        std::fs::File::create(db_dir.join("ledger").join("snapshot")).unwrap();

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(1, 5),
            5,
            &download_options(false, false),
        );

        assert_eq!(file_names(&db_dir), vec!["ledger", "user-notes.txt"]);
    }

    #[test]
    fn remove_rejected_download_keeps_the_ledger_and_the_other_trios_when_overriding() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_the_ledger_and_the_other_trios_when_overriding",
            true,
        );

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(2, 4),
            5,
            &download_options(true, true),
        );

        assert_eq!(
            file_names(&db_dir),
            vec!["immutable", "ledger", "protocolMagicId"]
        );
        assert_eq!(
            file_names(&db_dir.join("immutable")),
            vec![
                "00001.chunk",
                "00001.primary",
                "00001.secondary",
                "00005.chunk",
                "00005.primary",
                "00005.secondary",
            ]
        );
    }

    #[test]
    fn remove_rejected_download_keeps_the_network_magic_file_when_overriding() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_the_network_magic_file_when_overriding",
            false,
        );

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(3, 5),
            5,
            &download_options(false, true),
        );

        assert_eq!(file_names(&db_dir), vec!["immutable", "protocolMagicId"]);
    }

    #[test]
    fn remove_rejected_download_removes_the_download_on_a_merkle_proof_rejection() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_removes_the_download_on_a_merkle_proof_rejection",
            false,
        );
        let merkle_proof_rejection = anyhow::Error::from(
            CardanoDatabaseVerificationError::MerkleProofVerification(anyhow!("invalid proof")),
        )
        .context("Can not verify the cardano database");

        remove_rejected_download(
            &discard_logger(),
            &merkle_proof_rejection,
            &db_dir,
            &ImmutableFileRange::Range(1, 5),
            5,
            &download_options(false, false),
        );

        assert!(!db_dir.exists(), "nothing of the download must remain");
    }

    #[test]
    fn remove_rejected_download_keeps_everything_when_the_range_to_verify_is_invalid() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_everything_when_the_range_to_verify_is_invalid",
            true,
        );
        let invalid_range_error = anyhow::Error::from(
            CardanoDatabaseVerificationError::ImmutableFilesRangeCreation(anyhow!("invalid range")),
        )
        .context("Can not verify the cardano database");

        remove_rejected_download(
            &discard_logger(),
            &invalid_range_error,
            &db_dir,
            &ImmutableFileRange::Range(1, 5),
            5,
            &download_options(true, false),
        );

        assert_eq!(
            file_names(&db_dir),
            vec!["clean", "immutable", "ledger", "protocolMagicId"]
        );
        assert_eq!(file_names(&db_dir.join("immutable")).len(), 18);
    }

    #[test]
    fn remove_rejected_download_keeps_everything_when_the_verification_failed_with_another_error() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_everything_when_the_verification_failed_with_another_error",
            true,
        );
        let other_error = anyhow!("could not read an immutable file")
            .context("Can not verify the cardano database");

        remove_rejected_download(
            &discard_logger(),
            &other_error,
            &db_dir,
            &ImmutableFileRange::Range(1, 5),
            5,
            &download_options(true, false),
        );

        assert_eq!(
            file_names(&db_dir),
            vec!["clean", "immutable", "ledger", "protocolMagicId"]
        );
        assert_eq!(file_names(&db_dir.join("immutable")).len(), 18);
    }

    #[tokio::test]
    async fn is_rejection_recognizes_a_rejection_reported_by_the_verification_step() {
        let rejection =
            CardanoDatabaseVerificationError::MerkleProofVerification(anyhow!("invalid proof"));

        let error =
            CardanoDbUtils::wait_spinner(&MultiProgress::new(), async { Err::<(), _>(rejection) })
                .await
                .with_context(|| "Can not verify the cardano database")
                .unwrap_err();

        assert!(is_rejection(&error));
    }

    #[test]
    fn remove_rejected_download_keeps_everything_when_the_range_cannot_be_resolved() {
        let db_dir = downloaded_database_dir(
            "remove_rejected_download_keeps_everything_when_the_range_cannot_be_resolved",
            false,
        );

        remove_rejected_download(
            &discard_logger(),
            &immutable_files_rejection(),
            &db_dir,
            &ImmutableFileRange::Range(20, 30),
            5,
            &download_options(false, false),
        );

        assert_eq!(
            file_names(&db_dir),
            vec!["clean", "immutable", "protocolMagicId"]
        );
    }
}
