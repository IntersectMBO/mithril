use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use slog::{Logger, debug, info, trace, warn};

use mithril_common::StdResult;
use mithril_common::entities::FileUri;
use mithril_common::logging::LoggerExtensions;

use crate::FileUploader;
use crate::file_uploaders::FileUploadRetryPolicy;
use crate::file_uploaders::interface::retry;
use crate::tools::kubo_rpc_client::query::{
    IpfsAddQuery, IpfsFilesLsQuery, IpfsFilesMkdirQuery, IpfsFilesRmQuery, IpfsFilesStatQuery,
    IpfsKeyLsQuery, IpfsNamePublishQuery, IpfsPinRmQuery, IpfsVersionQuery,
};
use crate::tools::kubo_rpc_client::{IpfsMfsDirPath, KuboRpcClient};

/// IPFS Content Identifier (CID)
pub type IpfsCid = String;

/// Lifetime of the IPNS records published by the uploader in the DHT.
const IPNS_RECORD_LIFETIME: Duration = Duration::from_hours(5 * 24);
/// Cache TTL of the IPNS records published by the uploader.
const IPNS_RECORD_TTL: Duration = Duration::from_mins(30);

/// File uploader that stores files to IPFS
pub struct IpfsUploader {
    rpc_client: Arc<dyn IpfsBackendUploader>,
    ipfs_dir_path: IpfsMfsDirPath,
    ipns_key_name: Option<String>,
    retry_policy: FileUploadRetryPolicy,
    logger: Logger,
}

impl IpfsUploader {
    /// Create a new IPFS uploader
    pub fn new(
        rpc_client: Arc<dyn IpfsBackendUploader>,
        ipfs_dir_path: IpfsMfsDirPath,
        ipns_key_name: Option<String>,
        retry_policy: FileUploadRetryPolicy,
        logger: &Logger,
    ) -> Self {
        Self {
            rpc_client,
            ipfs_dir_path,
            ipns_key_name,
            retry_policy,
            logger: logger.new_with_component_name::<Self>(),
        }
    }

    /// Check that the IPFS backend answers, warning when it does not as uploads to IPFS fail until it does
    pub async fn check_backend_availability(&self) {
        match self.rpc_client.node_version().await {
            Ok(version) => info!(self.logger, "IPFS backend available"; "version" => version),
            Err(error) => warn!(
                self.logger,
                "IPFS backend unavailable, immutable files will not be uploaded to IPFS until it answers";
                "error" => ?error
            ),
        }
    }

    /// Upload a batch of files at once to the target IPFS MFS directory, returning the updated CID
    /// of the directory
    ///
    /// Compared to uploading the files one by one:
    /// - it checks if the target directory exists in IPFS only once
    /// - it batches the existence checks of the files by listing them using one `files ls` query
    pub async fn batch_upload_to_dir(&self, files: &[PathBuf]) -> StdResult<IpfsCid> {
        self.ensure_directory_exists().await?;

        let existing_entries = retry(
            || async { self.rpc_client.list_directory_files(&self.ipfs_dir_path).await },
            self.retry_policy(),
            format!(" Directory files listing: {}", self.ipfs_dir_path),
        )
        .await
        .with_context(|| "listing files in IPFS MFS directory")?;

        let mut uploaded_files = 0;
        for file_path in files {
            let filename =
                file_path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .with_context(|| {
                        format!(
                            "File path '{}' has no valid UTF-8 filename",
                            file_path.display()
                        )
                    })?;

            if existing_entries.contains(filename) {
                continue;
            }

            // We are bypassing retry-capable [FileUploader::upload] to avoid already batched checks, so we need to retry manually
            retry(
                || async { self.upload_missing_file_once(file_path).await },
                self.retry_policy(),
                format!(" Uploaded file path: {}", file_path.display()),
            )
            .await?;
            uploaded_files += 1;
        }

        let dir_cid = self.get_current_directory_cid().await?;
        debug!(
            self.logger, "Batch upload to IPFS finished";
            "dir_cid" => %dir_cid, "uploaded_files" => uploaded_files, "already_present_files" => files.len() - uploaded_files
        );

        self.publish_directory_to_ipns(&dir_cid).await;

        Ok(dir_cid)
    }

    /// Get the current directory CID, reflecting the latest state of the directory
    pub async fn get_current_directory_cid(&self) -> StdResult<IpfsCid> {
        retry(
            || async { self.rpc_client.get_dir_cid(&self.ipfs_dir_path).await },
            self.retry_policy(),
            format!(" Directory CID retrieval: {}", self.ipfs_dir_path),
        )
        .await
    }

    /// Discard a file from the target IPFS MFS directory: its content is unpinned and its entry
    /// is removed from the directory, allowing it to be uploaded again.
    ///
    /// Note: the content is not deleted, it stays available until garbage collected by the node.
    pub async fn discard_file(&self, filepath: &Path) -> StdResult<()> {
        retry(
            || async { self.discard_file_once(filepath).await },
            self.retry_policy(),
            format!(" Discarded file path: {}", filepath.display()),
        )
        .await
    }

    async fn discard_file_once(&self, filepath: &Path) -> StdResult<()> {
        let Some(cid) = self
            .rpc_client
            .file_exists(&self.ipfs_dir_path, filepath)
            .await
            .with_context(|| {
                format!(
                    "Failed to check if file '{}' exists in IPFS",
                    filepath.display()
                )
            })?
        else {
            return Ok(());
        };

        // Unpin before removing: the CID is only known through the MFS entry, so removing it
        // first would leave the content pinned forever if the unpin failed.
        // In this order a failed step can be retried, as unpinning a non-pinned CID succeeds.
        self.rpc_client
            .unpin(&cid)
            .await
            .with_context(|| format!("Failed to unpin file '{}' from IPFS", filepath.display()))?;
        self.rpc_client
            .remove_file(&self.ipfs_dir_path, filepath)
            .await
            .with_context(|| {
                format!(
                    "Failed to remove file '{}' from IPFS MFS",
                    filepath.display()
                )
            })?;
        debug!(self.logger, "File discarded from IPFS"; "file_path" => %filepath.display(), "cid" => %cid);

        Ok(())
    }

    async fn ensure_directory_exists(&self) -> StdResult<()> {
        retry(
            || async { self.rpc_client.create_dir(&self.ipfs_dir_path).await },
            self.retry_policy(),
            format!(" Directory creation: {}", self.ipfs_dir_path),
        )
        .await
        .with_context(|| {
            format!(
                "Failed to create directory '{}' in IPFS",
                self.ipfs_dir_path
            )
        })
    }

    async fn upload_file_once(&self, filepath: &Path) -> StdResult<FileUri> {
        self.ensure_directory_exists().await?;

        if let Some(cid) = self
            .rpc_client
            .file_exists(&self.ipfs_dir_path, filepath)
            .await
            .with_context(|| {
                format!(
                    "Failed to check if file '{}' exists in IPFS",
                    filepath.display()
                )
            })?
        {
            trace!(self.logger, "File already exists in IPFS"; "cid" => %cid);
            return Ok(FileUri(cid));
        }

        self.upload_missing_file_once(filepath).await
    }

    // Note: this method assumes that the target directory exists and the file does not exist in IPFS
    async fn upload_missing_file_once(&self, filepath: &Path) -> StdResult<FileUri> {
        trace!(self.logger, "Uploading file to IPFS"; "file_path" => %filepath.display());

        let cid = self
            .rpc_client
            .upload_file(filepath, &self.ipfs_dir_path)
            .await
            .with_context(|| format!("Failed to upload file '{}' to IPFS", filepath.display()))?;
        trace!(
            self.logger, "File upload to IPFS finished";
            "file_path" => %filepath.display(), "cid" => %cid
        );

        Ok(FileUri(cid))
    }

    /// Check that the given IPNS key is available in the IPFS node keystore, logging a warning
    /// if it is not or if the check fails.
    ///
    /// Allows logging a cleaner message than just relying on the error returned by the IPFS node.
    async fn check_ipns_key_availability(&self, ipns_key_name: &str) -> bool {
        match self.rpc_client.list_ipns_key_names().await {
            Ok(key_names) if key_names.iter().any(|name| name == ipns_key_name) => true,
            Ok(_) => {
                warn!(
                    self.logger, "IPNS key not found in the IPFS node, skipping publication of the directory to IPNS. The key must be imported in the IPFS node keystore";
                    "key_name" => ipns_key_name
                );
                false
            }
            Err(err) => {
                warn!(
                    self.logger, "Failed to list the IPFS node keys, skipping publication of the directory to IPNS";
                    "err" => ?err, "key_name" => ipns_key_name
                );
                false
            }
        }
    }

    async fn publish_directory_to_ipns(&self, dir_cid: &IpfsCid) {
        if let Some(key) = &self.ipns_key_name {
            if !self.check_ipns_key_availability(key).await {
                return;
            }

            trace!(self.logger, "Publishing dir to IPNS"; "dir_cid" => dir_cid, "key_name" => key);

            match self.rpc_client.publish_dir_to_ipns(dir_cid, key).await {
                Ok(()) => {
                    debug!(self.logger, "Directory published to IPNS"; "dir_cid" => dir_cid, "key_name" => key);
                }
                Err(err) => {
                    warn!(
                        self.logger, "Failed to publish directory to an IPNS record";
                        "err" => ?err, "dir_cid" => dir_cid, "key_name" => key
                    );
                }
            }
        }
    }
}

#[async_trait::async_trait]
impl FileUploader for IpfsUploader {
    async fn upload_without_retry(&self, filepath: &Path) -> StdResult<FileUri> {
        self.upload_file_once(filepath).await
    }

    fn retry_policy(&self) -> FileUploadRetryPolicy {
        self.retry_policy.clone()
    }
}

/// Backend trait for IPFS operations
#[cfg_attr(test, mockall::automock)]
#[async_trait::async_trait]
pub trait IpfsBackendUploader: Sync + Send {
    /// Create a directory in IPFS
    async fn create_dir(&self, dir_path: &IpfsMfsDirPath) -> StdResult<()>;

    /// Get the version of the IPFS node
    async fn node_version(&self) -> StdResult<String>;

    /// List the names of all entries in an MFS directory
    async fn list_directory_files(&self, dir_path: &IpfsMfsDirPath) -> StdResult<HashSet<String>>;

    /// Get the CID of a directory
    async fn get_dir_cid(&self, dir_path: &IpfsMfsDirPath) -> StdResult<IpfsCid>;

    /// Upload a file to IPFS and return its CID
    async fn upload_file(&self, file_path: &Path, mfs_path: &IpfsMfsDirPath) -> StdResult<IpfsCid>;

    /// Check if a file exists in a given MFS directory and return its CID if it does
    async fn file_exists(
        &self,
        mfs_dir_path: &IpfsMfsDirPath,
        file_path: &Path,
    ) -> StdResult<Option<IpfsCid>>;

    /// Remove a file from a given MFS directory
    async fn remove_file(&self, mfs_dir_path: &IpfsMfsDirPath, file_path: &Path) -> StdResult<()>;

    /// Unpin a CID, allowing it to be garbage collected
    async fn unpin(&self, cid: &IpfsCid) -> StdResult<()>;

    /// Publish a directory to IPNS using a given key
    async fn publish_dir_to_ipns(&self, dir_cid: &IpfsCid, key_name: &str) -> StdResult<()>;

    /// List the names of the keys available in the IPFS node keystore
    async fn list_ipns_key_names(&self) -> StdResult<Vec<String>>;
}

#[async_trait::async_trait]
impl IpfsBackendUploader for KuboRpcClient {
    async fn create_dir(&self, dir_path: &IpfsMfsDirPath) -> StdResult<()> {
        self.send(IpfsFilesMkdirQuery::create_mfs_directory(dir_path)).await
    }

    async fn node_version(&self) -> StdResult<String> {
        let response = self.send(IpfsVersionQuery).await?;
        Ok(response.version)
    }

    async fn list_directory_files(&self, dir_path: &IpfsMfsDirPath) -> StdResult<HashSet<String>> {
        let response = self.send(IpfsFilesLsQuery::new(dir_path)).await?;
        Ok(response.unwrap_or_default())
    }

    async fn get_dir_cid(&self, dir_path: &IpfsMfsDirPath) -> StdResult<IpfsCid> {
        let stat = self
            .send(IpfsFilesStatQuery::new(dir_path.as_ref()))
            .await?
            .with_context(|| format!("Directory {dir_path} does not exist in IPFS node",))?;
        Ok(stat.hash)
    }

    async fn upload_file(&self, file_path: &Path, mfs_path: &IpfsMfsDirPath) -> StdResult<IpfsCid> {
        let res = self
            .send(IpfsAddQuery::new_with_mfs_reference(file_path, mfs_path))
            .await?;
        Ok(res.hash)
    }

    async fn file_exists(
        &self,
        mfs_dir_path: &IpfsMfsDirPath,
        file_path: &Path,
    ) -> StdResult<Option<IpfsCid>> {
        let stat = self
            .send(IpfsFilesStatQuery::new(
                mfs_dir_path.join_file_name_from(file_path)?,
            ))
            .await?;
        Ok(stat.map(|stat| stat.hash))
    }

    async fn remove_file(&self, mfs_dir_path: &IpfsMfsDirPath, file_path: &Path) -> StdResult<()> {
        self.send(IpfsFilesRmQuery::new(
            mfs_dir_path.join_file_name_from(file_path)?,
        ))
        .await
    }

    async fn unpin(&self, cid: &IpfsCid) -> StdResult<()> {
        self.send(IpfsPinRmQuery::new(cid)).await
    }

    async fn publish_dir_to_ipns(&self, dir_cid: &IpfsCid, key_name: &str) -> StdResult<()> {
        let object_path = format!("/ipfs/{dir_cid}");
        self.send(
            IpfsNamePublishQuery::publish_to_ipns(object_path, key_name)
                .with_lifetime(IPNS_RECORD_LIFETIME)
                .with_ttl(IPNS_RECORD_TTL),
        )
        .await
    }

    async fn list_ipns_key_names(&self) -> StdResult<Vec<String>> {
        let keys = self.send(IpfsKeyLsQuery::new()).await?;
        Ok(keys.into_iter().map(|key| key.name).collect())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;
    use mockall::predicate::eq;

    use mithril_common::test::logging::MemoryDrainForTestInspector;
    use mithril_common::test::mock_extensions::MockBuilder;

    use crate::test::TestLogger;

    use super::*;

    impl IpfsUploader {
        pub(crate) fn new_for_test<P: Into<IpfsMfsDirPath>>(
            mfs_dir: P,
            mock_config: impl FnOnce(&mut MockIpfsBackendUploader),
        ) -> Self {
            Self::new(
                MockBuilder::configure(mock_config),
                mfs_dir.into(),
                None,
                FileUploadRetryPolicy::never(),
                &TestLogger::stdout(),
            )
        }

        fn with_ipns_key_name(mut self, key_name: &str) -> Self {
            self.ipns_key_name = Some(key_name.to_string());
            self
        }

        fn with_logger(mut self, logger: Logger) -> Self {
            self.logger = logger;
            self
        }
    }

    mod check_backend_availability {
        use super::*;

        fn uploader_with_memory_logger(
            mock_config: impl FnOnce(&mut MockIpfsBackendUploader),
        ) -> (IpfsUploader, MemoryDrainForTestInspector) {
            let (logger, log_inspector) = TestLogger::memory();
            let uploader =
                IpfsUploader::new_for_test(IpfsMfsDirPath::from("/test/dir"), mock_config)
                    .with_logger(logger);

            (uploader, log_inspector)
        }

        #[tokio::test]
        async fn logs_the_node_version_when_the_backend_answers() {
            let (uploader, log_inspector) = uploader_with_memory_logger(|mock| {
                mock.expect_node_version().returning(|| Ok("0.43.1".to_string()));
            });

            uploader.check_backend_availability().await;

            assert!(log_inspector.contains_log("IPFS backend available"));
            assert!(!log_inspector.contains_log("IPFS backend unavailable"));
        }

        #[tokio::test]
        async fn warns_when_the_backend_does_not_answer() {
            let (uploader, log_inspector) = uploader_with_memory_logger(|mock| {
                mock.expect_node_version()
                    .returning(|| Err(anyhow!("connection refused")));
            });

            uploader.check_backend_availability().await;

            assert!(log_inspector.contains_log(
                "IPFS backend unavailable, immutable files will not be uploaded to IPFS until it answers"
            ));
        }
    }

    #[tokio::test]
    async fn existing_file_is_not_uploaded_and_its_cid_is_returned() {
        let uploader = IpfsUploader::new_for_test(IpfsMfsDirPath::from("/test/dir"), |mock| {
            mock.expect_create_dir().returning(|_| Ok(()));
            mock.expect_file_exists()
                .with(
                    eq(IpfsMfsDirPath::from("/test/dir")),
                    eq(Path::new("/a/dummy-file.txt")),
                )
                .returning(|_, _| Ok(Some("existing".to_string())));
            mock.expect_upload_file().never();
        });

        let result = uploader
            .upload_without_retry(Path::new("/a/dummy-file.txt"))
            .await
            .unwrap();

        assert_eq!(FileUri("existing".to_string()), result);
    }

    #[tokio::test]
    async fn non_existing_file_is_uploaded_and_its_cid_is_returned() {
        let uploader = IpfsUploader::new_for_test(IpfsMfsDirPath::from("/test/dir"), |mock| {
            mock.expect_create_dir()
                .with(eq(IpfsMfsDirPath::from("/test/dir")))
                .returning(|_| Ok(()));
            mock.expect_file_exists()
                .with(
                    eq(IpfsMfsDirPath::from("/test/dir")),
                    eq(Path::new("/a/dummy-file.txt")),
                )
                .returning(|_, _| Ok(None));
            mock.expect_upload_file()
                .with(
                    eq(Path::new("/a/dummy-file.txt")),
                    eq(IpfsMfsDirPath::from("/test/dir")),
                )
                .returning(|_, _| Ok("test_cid".to_string()));
        });

        uploader
            .upload_without_retry(Path::new("/a/dummy-file.txt"))
            .await
            .unwrap();
    }

    mod batch_upload {
        use std::time::Duration;

        use anyhow::anyhow;

        use super::*;

        const MFS_DIR: &str = "/test/dir";

        #[tokio::test]
        async fn uploads_only_missing_files_and_returns_directory_cid() {
            let existing_files = HashSet::from(["already-uploaded.txt".to_string()]);

            let uploader = IpfsUploader::new_for_test(MFS_DIR, move |mock| {
                mock.expect_create_dir()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok(()))
                    .once();
                mock.expect_list_directory_files()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(move |_| Ok(existing_files))
                    .once();
                mock.expect_file_exists().never();
                mock.expect_upload_file()
                    .with(
                        eq(PathBuf::from("/local/new-file-1.txt")),
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                    )
                    .return_once(|_, _| Ok("file-1-cid".to_string()))
                    .once();
                mock.expect_upload_file()
                    .with(
                        eq(PathBuf::from("/other/new-file-2.txt")),
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                    )
                    .return_once(|_, _| Ok("file-2-cid".to_string()))
                    .once();
                mock.expect_get_dir_cid()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
                mock.expect_publish_dir_to_ipns().never();
            });

            let directory_cid = uploader
                .batch_upload_to_dir(&[
                    PathBuf::from("/local/already-uploaded.txt"),
                    PathBuf::from("/local/new-file-1.txt"),
                    PathBuf::from("/other/new-file-2.txt"),
                ])
                .await
                .unwrap();

            assert_eq!("directory-cid", directory_cid);
        }

        #[tokio::test]
        async fn publish_directory_cid_to_ipns_using_key_name_if_configured() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, move |mock| {
                mock.expect_create_dir()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok(()))
                    .once();
                mock.expect_list_directory_files()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(move |_| Ok(HashSet::new()))
                    .once();
                mock.expect_file_exists().never();
                mock.expect_upload_file()
                    .with(
                        eq(PathBuf::from("/local/new-file-1.txt")),
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                    )
                    .return_once(|_, _| Ok("file-1-cid".to_string()))
                    .once();
                mock.expect_get_dir_cid()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
                mock.expect_list_ipns_key_names()
                    .return_once(|| Ok(vec!["self".to_string(), "test-key-name".to_string()]))
                    .once();
                mock.expect_publish_dir_to_ipns()
                    .with(eq("directory-cid".to_string()), eq("test-key-name"))
                    .return_once(|_, _| Ok(()))
                    .once();
            })
            .with_ipns_key_name("test-key-name");

            let directory_cid = uploader
                .batch_upload_to_dir(&[PathBuf::from("/local/new-file-1.txt")])
                .await
                .unwrap();

            assert_eq!("directory-cid", directory_cid);
        }

        #[tokio::test]
        async fn support_retry() {
            let mut uploader = IpfsUploader::new_for_test(MFS_DIR, move |mock| {
                mock.expect_create_dir()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok(()))
                    .once();
                mock.expect_list_directory_files()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(move |_| Ok(HashSet::new()))
                    .once();
                mock.expect_upload_file()
                    .with(
                        eq(PathBuf::from("/local/new-file.txt")),
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                    )
                    .return_once(|_, _| Err(anyhow!("first upload failed")))
                    .once();
                mock.expect_upload_file()
                    .with(
                        eq(PathBuf::from("/local/new-file.txt")),
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                    )
                    .return_once(|_, _| Ok("file-cid".to_string()))
                    .once();
                mock.expect_get_dir_cid()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
            });
            uploader.retry_policy = FileUploadRetryPolicy {
                attempts: 2,
                delay_between_attempts: Duration::from_millis(5),
            };

            let directory_cid = uploader
                .batch_upload_to_dir(&[PathBuf::from("/local/new-file.txt")])
                .await
                .unwrap();

            assert_eq!("directory-cid", directory_cid);
        }

        #[tokio::test]
        async fn retries_directory_cid_retrieval() {
            let mut uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_get_dir_cid()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Err(anyhow!("first get directory CID failed")))
                    .once();
                mock.expect_get_dir_cid()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
            });
            uploader.retry_policy = FileUploadRetryPolicy {
                attempts: 2,
                delay_between_attempts: Duration::from_millis(5),
            };

            let directory_cid = uploader.get_current_directory_cid().await.unwrap();

            assert_eq!("directory-cid", directory_cid);
        }

        #[tokio::test]
        async fn retries_directory_creation() {
            let mut uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Err(anyhow!("first create directory failed")))
                    .once();
                mock.expect_create_dir()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok(()))
                    .once();
            });
            uploader.retry_policy = FileUploadRetryPolicy {
                attempts: 2,
                delay_between_attempts: Duration::from_millis(5),
            };

            uploader.ensure_directory_exists().await.unwrap();
        }

        #[tokio::test]
        async fn retries_directory_files_listing() {
            let mut uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir().return_once(|_| Ok(())).once();
                mock.expect_list_directory_files()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Err(anyhow!("first listing failed")))
                    .once();
                mock.expect_list_directory_files()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok(HashSet::from(["existing-file.txt".to_string()])))
                    .once();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid()
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
            });
            uploader.retry_policy = FileUploadRetryPolicy {
                attempts: 2,
                delay_between_attempts: Duration::from_millis(5),
            };

            let directory_cid = uploader
                .batch_upload_to_dir(&[PathBuf::from("/local/existing-file.txt")])
                .await
                .unwrap();

            assert_eq!("directory-cid", directory_cid);
        }

        #[tokio::test]
        async fn empty_batch_returns_current_directory_cid_without_uploading_files() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok(()))
                    .once();
                mock.expect_list_directory_files()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok(HashSet::new()))
                    .once();
                mock.expect_file_exists().never();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
            });

            let directory_cid = uploader.batch_upload_to_dir(&[]).await.unwrap();

            assert_eq!("directory-cid", directory_cid);
        }

        #[tokio::test]
        async fn returns_error_when_a_file_path_has_no_filename() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir().return_once(|_| Ok(())).once();
                mock.expect_list_directory_files()
                    .return_once(|_| Ok(HashSet::new()))
                    .once();
                mock.expect_file_exists().never();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid().never();
            });

            uploader
                .batch_upload_to_dir(&[PathBuf::new()])
                .await
                .expect_err("a path without a filename should fail");
        }

        #[tokio::test]
        async fn returns_error_when_directory_creation_fails() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Err(anyhow!("create directory failure")))
                    .once();
                mock.expect_list_directory_files().never();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid().never();
            });

            uploader
                .batch_upload_to_dir(&[PathBuf::from("new-file.txt")])
                .await
                .expect_err("directory creation failure should be returned");
        }

        #[tokio::test]
        async fn returns_error_when_listing_directory_files_fails() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir().return_once(|_| Ok(())).once();
                mock.expect_list_directory_files()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Err(anyhow!("list directory failure")))
                    .once();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid().never();
            });

            uploader
                .batch_upload_to_dir(&[PathBuf::from("new-file.txt")])
                .await
                .expect_err("directory listing failure should be returned");
        }

        #[tokio::test]
        async fn returns_error_when_uploading_a_missing_file_fails() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir().return_once(|_| Ok(())).once();
                mock.expect_list_directory_files()
                    .return_once(|_| Ok(HashSet::new()))
                    .once();
                mock.expect_file_exists().never();
                mock.expect_upload_file()
                    .with(
                        eq(PathBuf::from("/local/new-file.txt")),
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                    )
                    .return_once(|_, _| Err(anyhow!("upload failure")))
                    .once();
                mock.expect_get_dir_cid().never();
            });

            uploader
                .batch_upload_to_dir(&[PathBuf::from("/local/new-file.txt")])
                .await
                .expect_err("file upload failure should be returned");
        }

        #[tokio::test]
        async fn returns_error_when_retrieving_directory_cid_fails() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_create_dir().return_once(|_| Ok(())).once();
                mock.expect_list_directory_files()
                    .return_once(|_| Ok(HashSet::new()))
                    .once();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid()
                    .with(eq(IpfsMfsDirPath::from(MFS_DIR)))
                    .return_once(|_| Err(anyhow!("get directory CID failure")))
                    .once();
            });

            uploader
                .batch_upload_to_dir(&[])
                .await
                .expect_err("directory CID retrieval failure should be returned");
        }

        #[tokio::test]
        async fn log_error_as_warning_and_continue_without_failing_if_publishing_to_ipns_fails() {
            let (logger, log_inspector) = TestLogger::memory();
            let uploader = IpfsUploader::new_for_test(MFS_DIR, move |mock| {
                mock.expect_create_dir().return_once(|_| Ok(())).once();
                mock.expect_list_directory_files()
                    .return_once(|_| Ok(HashSet::new()))
                    .once();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid()
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
                mock.expect_list_ipns_key_names()
                    .return_once(|| Ok(vec!["test-key-name".to_string()]))
                    .once();
                mock.expect_publish_dir_to_ipns()
                    .return_once(|_, _| Err(anyhow!("publish dir to ipns failure")))
                    .once();
            })
            .with_ipns_key_name("test-key-name")
            .with_logger(logger);

            let directory_cid = uploader.batch_upload_to_dir(&[]).await.unwrap();

            assert_eq!("directory-cid", directory_cid);
            assert!(log_inspector.contains_log("publish dir to ipns failure"));
        }

        #[tokio::test]
        async fn skip_publishing_to_ipns_without_failing_if_ipns_key_is_not_available() {
            let (logger, log_inspector) = TestLogger::memory();
            let uploader = IpfsUploader::new_for_test(MFS_DIR, move |mock| {
                mock.expect_create_dir().return_once(|_| Ok(())).once();
                mock.expect_list_directory_files()
                    .return_once(|_| Ok(HashSet::new()))
                    .once();
                mock.expect_upload_file().never();
                mock.expect_get_dir_cid()
                    .return_once(|_| Ok("directory-cid".to_string()))
                    .once();
                mock.expect_list_ipns_key_names()
                    .return_once(|| Ok(vec!["self".to_string()]))
                    .once();
                mock.expect_publish_dir_to_ipns().never();
            })
            .with_ipns_key_name("test-key-name")
            .with_logger(logger);

            let directory_cid = uploader.batch_upload_to_dir(&[]).await.unwrap();

            assert_eq!("directory-cid", directory_cid);
            assert!(log_inspector.contains_log("IPNS key not found in the IPFS node"));
        }
    }

    mod discard_file {
        use mockall::Sequence;

        use super::*;

        const MFS_DIR: &str = "/test/dir";

        #[tokio::test]
        async fn unpins_then_removes_an_existing_file() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                let mut seq = Sequence::new();
                mock.expect_file_exists()
                    .with(
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                        eq(Path::new("/a/00001.tar.zst")),
                    )
                    .returning(|_, _| Ok(Some("file_cid".to_string())))
                    .once()
                    .in_sequence(&mut seq);
                mock.expect_unpin()
                    .with(eq("file_cid".to_string()))
                    .returning(|_| Ok(()))
                    .once()
                    .in_sequence(&mut seq);
                mock.expect_remove_file()
                    .with(
                        eq(IpfsMfsDirPath::from(MFS_DIR)),
                        eq(Path::new("/a/00001.tar.zst")),
                    )
                    .returning(|_, _| Ok(()))
                    .once()
                    .in_sequence(&mut seq);
            });

            uploader.discard_file(Path::new("/a/00001.tar.zst")).await.unwrap();
        }

        #[tokio::test]
        async fn does_nothing_if_the_file_does_not_exist() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_file_exists().returning(|_, _| Ok(None));
                mock.expect_unpin().never();
                mock.expect_remove_file().never();
            });

            uploader.discard_file(Path::new("/a/00001.tar.zst")).await.unwrap();
        }

        #[tokio::test]
        async fn returns_error_when_checking_file_existence_fails() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_file_exists()
                    .returning(|_, _| Err(anyhow!("stat failure")));
                mock.expect_unpin().never();
                mock.expect_remove_file().never();
            });

            uploader
                .discard_file(Path::new("/a/00001.tar.zst"))
                .await
                .unwrap_err();
        }

        #[tokio::test]
        async fn does_not_remove_the_file_when_unpinning_fails() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_file_exists()
                    .returning(|_, _| Ok(Some("file_cid".to_string())));
                mock.expect_unpin().returning(|_| Err(anyhow!("unpin failure")));
                mock.expect_remove_file().never();
            });

            uploader
                .discard_file(Path::new("/a/00001.tar.zst"))
                .await
                .unwrap_err();
        }

        #[tokio::test]
        async fn returns_error_when_removing_the_file_fails() {
            let uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                mock.expect_file_exists()
                    .returning(|_, _| Ok(Some("file_cid".to_string())));
                mock.expect_unpin().returning(|_| Ok(()));
                mock.expect_remove_file().returning(|_, _| Err(anyhow!("rm failure")));
            });

            uploader
                .discard_file(Path::new("/a/00001.tar.zst"))
                .await
                .unwrap_err();
        }

        #[tokio::test]
        async fn retries_the_whole_discard_when_a_step_fails() {
            let mut uploader = IpfsUploader::new_for_test(MFS_DIR, |mock| {
                let mut seq = Sequence::new();
                mock.expect_file_exists()
                    .returning(|_, _| Ok(Some("file_cid".to_string())))
                    .once()
                    .in_sequence(&mut seq);
                mock.expect_unpin().returning(|_| Ok(())).once().in_sequence(&mut seq);
                mock.expect_remove_file()
                    .returning(|_, _| Err(anyhow!("rm failure")))
                    .once()
                    .in_sequence(&mut seq);
                mock.expect_file_exists()
                    .returning(|_, _| Ok(Some("file_cid".to_string())))
                    .once()
                    .in_sequence(&mut seq);
                mock.expect_unpin().returning(|_| Ok(())).once().in_sequence(&mut seq);
                mock.expect_remove_file()
                    .returning(|_, _| Ok(()))
                    .once()
                    .in_sequence(&mut seq);
            });
            uploader.retry_policy = FileUploadRetryPolicy {
                attempts: 2,
                delay_between_attempts: Duration::from_millis(5),
            };

            uploader.discard_file(Path::new("/a/00001.tar.zst")).await.unwrap();
        }
    }

    mod check_ipns_key_availability {
        use anyhow::anyhow;

        use super::*;

        #[tokio::test]
        async fn key_is_available_if_listed_in_the_ipfs_node_keys() {
            let (logger, log_inspector) = TestLogger::memory();
            let uploader = IpfsUploader::new_for_test("/test", |mock| {
                mock.expect_list_ipns_key_names()
                    .return_once(|| Ok(vec!["self".to_string(), "test-key-name".to_string()]))
                    .once();
            })
            .with_logger(logger);

            assert!(uploader.check_ipns_key_availability("test-key-name").await);
            assert!(!log_inspector.contains_log("test-key-name"));
        }

        #[tokio::test]
        async fn key_is_not_available_and_warn_if_not_listed_in_the_ipfs_node_keys() {
            let (logger, log_inspector) = TestLogger::memory();
            let uploader = IpfsUploader::new_for_test("/test", |mock| {
                mock.expect_list_ipns_key_names()
                    .return_once(|| Ok(vec!["self".to_string(), "another-key".to_string()]))
                    .once();
            })
            .with_logger(logger);

            assert!(!uploader.check_ipns_key_availability("test-key-name").await);
            assert!(log_inspector.contains_log("IPNS key not found in the IPFS node"));
            assert!(log_inspector.contains_log("test-key-name"));
        }

        #[tokio::test]
        async fn key_is_not_available_and_warn_if_listing_the_ipfs_node_keys_fails() {
            let (logger, log_inspector) = TestLogger::memory();
            let uploader = IpfsUploader::new_for_test("/test", |mock| {
                mock.expect_list_ipns_key_names()
                    .return_once(|| Err(anyhow!("list ipns keys failure")))
                    .once();
            })
            .with_logger(logger);

            assert!(!uploader.check_ipns_key_availability("test-key-name").await);
            assert!(log_inspector.contains_log("Failed to list the IPFS node keys"));
            assert!(log_inspector.contains_log("list ipns keys failure"));
        }
    }
}
