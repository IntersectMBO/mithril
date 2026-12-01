use std::path::Path;
use std::time::Duration;

use anyhow::{Context, anyhow};
use async_trait::async_trait;
use futures::stream::StreamExt;
use reqwest::{
    Response, StatusCode, Url,
    header::{AUTHORIZATION, HeaderMap, HeaderValue},
};
use serde::Deserialize;
use slog::{Logger, debug, warn};

use mithril_common::{StdError, StdResult, logging::LoggerExtensions};

use crate::common::CompressionAlgorithm;
use crate::feedback::FeedbackSender;
use crate::file_downloader::interface::FileDownloaderUnreachable;
use crate::utils::url;

use super::streaming::{self, DownloadedStream};
use super::{FileDownloader, FileDownloaderUri, interface::DownloadEvent};

/// Timeout of each successive attempt of the existence check, retried only when it times out.
///
/// The first attempts are short as each one warms up the Kubo node (fetched blocks, connected
/// providers) for the next.
const EXISTENCE_CHECK_DEFAULT_TIMEOUTS: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(15),
];
const KUBO_RPC_API_CHECK_DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum time to wait for the next chunk of a Kubo RPC response
const KUBO_RPC_API_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// A file downloader that downloads content from IPFS through a Kubo node's RPC API.
///
/// Handled Kubo RPC api specifics:
/// - requests are `POST`s.
/// - a missing block is reported as a `500` response whose *body* explains the failure, not as a `404`.
/// - Kubo does not set `content-length`, so the size must be retrieved with a separate RPC call.
/// - the RPC base URL is checked with a `version` call, as any HTTP server accepts the other calls.
pub struct IpfsFileDownloader {
    http_client: reqwest::Client,
    /// Base URL of the Kubo node's RPC API, e.g. `http://127.0.0.1:5001/`.
    rpc_base_url: Url,
    feedback_sender: FeedbackSender,
    existence_check_timeouts: Vec<Duration>,
    /// Timeout of the check that the RPC base URL answers as a Kubo RPC API.
    kubo_rpc_api_check_timeout: Duration,
    logger: Logger,
}

/// Response body of a Kubo `files/stat` call.
///
/// See: https://docs.ipfs.tech/reference/kubo/rpc/#api-v0-files-stat
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FilesStatResponse {
    size: u64,
}

/// Response body of a Kubo `version` call.
///
/// See: https://docs.ipfs.tech/reference/kubo/rpc/#api-v0-version
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct VersionResponse {
    version: String,
}

impl IpfsFileDownloader {
    /// Constructs a new `IpfsFileDownloader`.
    ///
    /// If `auth_token` is set, it is sent as a Bearer token with every request, to authenticate to
    /// a Kubo RPC API protected by `API.Authorizations`. If the `rpc_base_url` also contains
    /// credentials, they take precedence and the token is ignored with a warning.
    pub fn new(
        rpc_base_url: Url,
        feedback_sender: FeedbackSender,
        logger: Logger,
        auth_token: Option<String>,
    ) -> StdResult<Self> {
        let logger = logger.new_with_component_name::<Self>();
        let mut headers = HeaderMap::new();
        if let Some(auth_token) = auth_token {
            if !rpc_base_url.username().is_empty() || rpc_base_url.password().is_some() {
                warn!(
                    logger,
                    "The IPFS RPC URL contains credentials, they take precedence over the IPFS RPC authentication token which is ignored"
                );
            } else {
                if auth_token.is_empty() {
                    return Err(anyhow!(
                        "The IPFS RPC authentication token must not be empty"
                    ));
                }
                let mut value = HeaderValue::from_str(&format!("Bearer {auth_token}"))
                    .with_context(|| "Invalid Kubo RPC token")?;
                value.set_sensitive(true);
                headers.insert(AUTHORIZATION, value);
            }
        }

        let mut http_client_builder = reqwest::ClientBuilder::new();
        if url::is_loopback(&rpc_base_url) {
            // A system proxy can't reach a local Kubo node, calls through it would fail
            http_client_builder = http_client_builder.no_proxy();
        }

        let http_client = http_client_builder
            .default_headers(headers)
            .read_timeout(KUBO_RPC_API_READ_TIMEOUT)
            .build()
            .with_context(|| "Building http client for IpfsFileDownloader failed")?;

        Ok(Self {
            http_client,
            rpc_base_url: url::enforce_trailing_slash(rpc_base_url),
            feedback_sender,
            existence_check_timeouts: EXISTENCE_CHECK_DEFAULT_TIMEOUTS.to_vec(),
            kubo_rpc_api_check_timeout: KUBO_RPC_API_CHECK_DEFAULT_TIMEOUT,
            logger,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_existence_check_timeouts(mut self, timeouts: Vec<Duration>) -> Self {
        self.existence_check_timeouts = timeouts;
        self
    }

    #[cfg(test)]
    pub(crate) fn with_kubo_rpc_api_check_timeout(mut self, timeout: Duration) -> Self {
        self.kubo_rpc_api_check_timeout = timeout;
        self
    }

    fn endpoint(&self, route: &str) -> StdResult<Url> {
        self.rpc_base_url
            .join(route)
            .with_context(|| format!("Could not build Kubo RPC endpoint for route '{route}'"))
    }

    /// POST to a Kubo RPC `route` with the given IPFS path (`ipfs://<directory-CID>/<filename>`) as
    /// its `arg` query parameter.
    ///
    /// The POST is attempted with each of the `timeouts` in turn, the next attempt being made only
    /// if the previous one timed out. Without `timeouts`, a single attempt is made without timeout.
    async fn post(
        &self,
        route: &str,
        ipfs_path: &str,
        timeouts: &[Duration],
    ) -> StdResult<Response> {
        let endpoint = self.endpoint(route)?;
        let mut timeouts = timeouts.iter();
        let response = loop {
            debug!(self.logger, "POST Kubo RPC"; "route" => route, "ipfs_path" => ipfs_path);
            let mut response_builder =
                self.http_client.post(endpoint.clone()).query(&[("arg", ipfs_path)]);
            if let Some(timeout) = timeouts.next() {
                response_builder = response_builder.timeout(*timeout);
            }

            match response_builder.send().await {
                Err(err) if err.is_timeout() && timeouts.len() > 0 => {
                    debug!(self.logger, "Kubo RPC timed out, retrying"; "route" => route, "ipfs_path" => ipfs_path);
                }
                result => break result,
            }
        };

        let response = response.map_err(|err| {
            if err.is_connect() || err.is_timeout() {
                anyhow!(FileDownloaderUnreachable {
                    source: "IPFS",
                    uri: ipfs_path.to_string()
                })
            } else {
                anyhow!(err)
            }
            .context(format!(
                "Cannot perform a POST to Kubo route '{route}' for arg='{ipfs_path}'"
            ))
        })?;

        if response.status().is_success() {
            Ok(response)
        } else {
            Err(Self::kubo_error(ipfs_path, response).await)
        }
    }

    /// Kubo reports a missing block through a `500` response whose *body* carries the error,
    /// not through a `404` status code, so we need to inspect the body text to tell "not found"
    /// apart from any other failure.
    ///
    /// Note: a `"context deadline exceeded"` body (Kubo timing out while resolving the path over
    /// the network) is deliberately *not* treated as "not found": it can also happen for content
    /// that does exist but is slow to resolve, so misclassifying it would be misleading.
    async fn kubo_error(ipfs_path: &str, response: Response) -> StdError {
        let status = response.status();
        let body = response.text().await.unwrap_or_else(|e| e.to_string());

        if body.contains("no link named") {
            anyhow!("Location='{ipfs_path}' not found")
        } else {
            anyhow!("Unhandled error {status}: {body}")
        }
    }

    /// Check that the RPC base URL answers as a Kubo RPC API.
    pub async fn check_kubo_rpc_api(&self) -> StdResult<()> {
        let rpc_base_url = self.rpc_base_url_without_credentials();
        match self.fetch_kubo_version().await {
            Ok(version) => {
                debug!(self.logger, "Kubo RPC API available"; "version" => version);
                Ok(())
            }
            Err(error) => match error.downcast_ref::<reqwest::Error>() {
                Some(error) if error.is_connect() => {
                    Err(anyhow!("Cannot reach the Kubo RPC API at '{rpc_base_url}'"))
                }
                Some(error) if error.is_timeout() => Err(anyhow!(
                    "Kubo RPC API at '{rpc_base_url}' did not answer within {:?}",
                    self.kubo_rpc_api_check_timeout
                )),
                Some(error) if error.status() == Some(StatusCode::FORBIDDEN) => Err(anyhow!(
                    "Kubo RPC API at '{rpc_base_url}' refused the authentication, check the IPFS RPC authentication token or the credentials of the IPFS RPC URL"
                )),
                _ => Err(anyhow!(
                    "IPFS RPC URL '{rpc_base_url}' does not answer as a Kubo RPC API: {error:#}"
                )),
            },
        }
    }

    fn rpc_base_url_without_credentials(&self) -> Url {
        let mut rpc_base_url = self.rpc_base_url.clone();
        let _ = rpc_base_url.set_username("");
        let _ = rpc_base_url.set_password(None);

        rpc_base_url
    }

    async fn fetch_kubo_version(&self) -> StdResult<String> {
        let response = self
            .http_client
            .post(self.endpoint("api/v0/version")?)
            .timeout(self.kubo_rpc_api_check_timeout)
            .send()
            .await?
            .error_for_status()?;
        let version: VersionResponse = response
            .json()
            .await
            .with_context(|| "Failed to deserialize Kubo version response")?;

        Ok(version.version)
    }

    async fn file_size(&self, ipfs_path: &str) -> StdResult<u64> {
        let response = self
            .post(
                "api/v0/files/stat",
                ipfs_path,
                &self.existence_check_timeouts,
            )
            .await?;
        let stat: FilesStatResponse = response
            .json()
            .await
            .with_context(|| "Failed to deserialize Kubo files/stat response")?;

        Ok(stat.size)
    }

    /// Open the `ipfs_path` as a byte stream fetched from Kubo.
    ///
    /// The preliminary `files/stat` call both resolves the size (there is no `content-length`
    /// header to rely on) and acts as the existence check.
    async fn open_stream(&self, ipfs_path: &str) -> StdResult<DownloadedStream> {
        let size = self.file_size(ipfs_path).await?;
        let response = self.post("api/v0/cat", ipfs_path, &[]).await?;
        let stream = response
            .bytes_stream()
            .map(|item| item.map(|chunk| chunk.to_vec()).map_err(Into::into))
            .boxed();

        Ok(DownloadedStream { stream, size })
    }
}

#[async_trait]
impl FileDownloader for IpfsFileDownloader {
    async fn download_unpack(
        &self,
        location: &FileDownloaderUri,
        _file_size: u64,
        target_dir: &Path,
        compression_algorithm: Option<CompressionAlgorithm>,
        download_event_type: DownloadEvent,
    ) -> StdResult<()> {
        // `location` is expected a path in the form `ipfs://<directory-CID>/<filename>`.
        let ipfs_path = location.as_str();
        let downloaded = self.open_stream(ipfs_path).await?;

        streaming::download_unpack(
            &self.feedback_sender,
            downloaded,
            target_dir,
            compression_algorithm,
            download_event_type,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::Arc;

    use httpmock::Method::POST;
    use httpmock::MockServer;

    use mithril_common::{entities::FileUri, temp_dir_create};

    use crate::feedback::{
        FeedbackReceiver, MithrilEvent, MithrilEventCardanoDatabase, StackFeedbackReceiver,
    };
    use crate::test_utils::TestLogger;

    use super::*;

    fn downloader(server: &MockServer, feedback_sender: FeedbackSender) -> IpfsFileDownloader {
        IpfsFileDownloader::new(
            Url::parse(&server.base_url()).unwrap(),
            feedback_sender,
            TestLogger::stdout(),
            None,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn downloading_ipfs_file_send_feedback() {
        let target_dir = temp_dir_create!();
        let content = "Hello, world!";
        let size = content.len() as u64;
        let ipfs_path = "ipfs://QmDummyDirCid/00006.tar.zst";
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST)
                .path("/api/v0/files/stat")
                .query_param("arg", ipfs_path);
            then.status(200)
                .json_body(serde_json::json!({"Key": "bafkreidummy", "Size": size}));
        });
        server.mock(|when, then| {
            when.method(POST).path("/api/v0/cat").query_param("arg", ipfs_path);
            then.status(200).body(content);
        });
        let feedback_receiver = Arc::new(StackFeedbackReceiver::new());
        let feedback_receiver_clone = feedback_receiver.clone() as Arc<dyn FeedbackReceiver>;
        let ipfs_file_downloader =
            downloader(&server, FeedbackSender::new(&[feedback_receiver_clone]));
        let download_id = "id".to_string();

        ipfs_file_downloader
            .download_unpack(
                &FileDownloaderUri::FileUri(FileUri(ipfs_path.to_string())),
                0,
                &target_dir,
                None,
                DownloadEvent::Digest {
                    download_id: download_id.clone(),
                },
            )
            .await
            .unwrap();

        let expected_events = vec![
            MithrilEvent::CardanoDatabase(MithrilEventCardanoDatabase::DigestDownloadStarted {
                download_id: download_id.clone(),
                size,
            }),
            MithrilEvent::CardanoDatabase(MithrilEventCardanoDatabase::DigestDownloadProgress {
                download_id: download_id.clone(),
                downloaded_bytes: size,
                size,
            }),
            MithrilEvent::CardanoDatabase(MithrilEventCardanoDatabase::DigestDownloadCompleted {
                download_id: download_id.clone(),
            }),
        ];
        assert_eq!(expected_events, feedback_receiver.stacked_events());
    }

    #[tokio::test]
    async fn missing_block_reported_through_500_body_is_turned_into_a_not_found_error() {
        let target_dir = temp_dir_create!();
        let ipfs_path = "ipfs://QmRoiDvkuGRg4tjWabNp4Y5jxbUS8FFNFn9pDopqfbtfW2/00007.tar.zst";
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path("/api/v0/files/stat").query_param("arg", ipfs_path);
            then.status(500).json_body(serde_json::json!({
                "Message": "no link named \"00007.tar.zst\" under QmRoiDvkuGRg4tjWabNp4Y5jxbUS8FFNFn9pDopqfbtfW2",
                "Code": 0,
                "Type": "error"
            }));
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]));

        let error = ipfs_file_downloader
            .download_unpack(
                &FileDownloaderUri::FileUri(FileUri(ipfs_path.to_string())),
                0,
                &target_dir,
                None,
                DownloadEvent::Digest {
                    download_id: "id".to_string(),
                },
            )
            .await
            .unwrap_err();

        assert!(
            error
                .to_string()
                .contains(&format!("Location='{ipfs_path}' not found")),
            "unexpected error: {error:?}"
        );
    }

    #[tokio::test]
    async fn files_stat_is_retried_with_the_next_timeout_when_it_times_out() {
        let ipfs_path = "ipfs://QmRoiDvkuGRg4tjWabNp4Y5jxbUS8FFNFn9pDopqfbtfW2/00007.tar.zst";
        let server = MockServer::start();
        let files_stat_mock = server.mock(|when, then| {
            when.method(POST)
                .path("/api/v0/files/stat")
                .query_param("arg", ipfs_path);
            then.delay(Duration::from_millis(100))
                .status(200)
                .json_body(serde_json::json!({"Key": "bafkreidummy", "Size": 42}));
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]))
            .with_existence_check_timeouts(vec![Duration::from_millis(10), Duration::from_secs(2)]);

        let size = ipfs_file_downloader.file_size(ipfs_path).await.unwrap();

        assert_eq!(42, size);
        files_stat_mock.assert_calls(2);
    }

    #[tokio::test]
    async fn files_stat_timeout_of_every_attempt_raise_unreachable_file_downloader_error() {
        let target_dir = temp_dir_create!();
        let ipfs_path = "ipfs://QmRoiDvkuGRg4tjWabNp4Y5jxbUS8FFNFn9pDopqfbtfW2/00007.tar.zst";
        let server = MockServer::start();
        let files_stat_mock = server.mock(|when, then| {
            when.method(POST)
                .path("/api/v0/files/stat")
                .query_param("arg", ipfs_path);
            then.delay(Duration::from_millis(100));
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]))
            .with_existence_check_timeouts(vec![
                Duration::from_millis(10),
                Duration::from_millis(20),
            ]);

        let error = ipfs_file_downloader
            .download_unpack(
                &FileDownloaderUri::FileUri(FileUri(ipfs_path.to_string())),
                0,
                &target_dir,
                None,
                DownloadEvent::Digest {
                    download_id: "id".to_string(),
                },
            )
            .await
            .unwrap_err();

        assert_eq!(
            Some(&FileDownloaderUnreachable {
                source: "IPFS",
                uri: ipfs_path.to_string(),
            }),
            error.downcast_ref::<FileDownloaderUnreachable>()
        );
        files_stat_mock.assert_calls(2);
    }

    #[tokio::test]
    async fn kubo_rpc_api_check_succeeds_when_rpc_url_answers_as_a_kubo_rpc_api() {
        let server = MockServer::start();
        let version_mock = server.mock(|when, then| {
            when.method(POST).path("/api/v0/version");
            then.status(200)
                .json_body(serde_json::json!({"Version": "0.43.1", "Commit": "", "Repo": "18"}));
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]));

        ipfs_file_downloader.check_kubo_rpc_api().await.unwrap();

        version_mock.assert();
    }

    #[tokio::test]
    async fn kubo_rpc_api_check_fails_when_rpc_url_does_not_answer_as_a_kubo_rpc_api() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path("/api/v0/version");
            then.status(401).body("<html><body>Unauthorized</body></html>");
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]));

        let error = ipfs_file_downloader.check_kubo_rpc_api().await.unwrap_err();

        assert!(
            error.to_string().contains("does not answer as a Kubo RPC API"),
            "unexpected error: {error:?}"
        );
    }

    #[tokio::test]
    async fn kubo_rpc_api_check_fails_without_credentials_when_rpc_url_answers_a_non_kubo_body() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path("/api/v0/version");
            then.status(200).body("<html><body>IPFS gateway</body></html>");
        });
        let mut rpc_base_url = Url::parse(&server.base_url()).unwrap();
        rpc_base_url.set_username("user").unwrap();
        rpc_base_url.set_password(Some("secret-password")).unwrap();
        let ipfs_file_downloader = IpfsFileDownloader::new(
            rpc_base_url,
            FeedbackSender::new(&[]),
            TestLogger::stdout(),
            None,
        )
        .unwrap();

        let error = ipfs_file_downloader.check_kubo_rpc_api().await.unwrap_err();

        assert!(
            error.to_string().contains("does not answer as a Kubo RPC API"),
            "unexpected error: {error:?}"
        );
        assert!(
            !format!("{error:?}").contains("secret-password"),
            "credentials leaked: {error:?}"
        );
    }

    #[tokio::test]
    async fn kubo_rpc_api_check_fails_without_credentials_when_kubo_rpc_api_is_unreachable() {
        let closed_port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let ipfs_file_downloader = IpfsFileDownloader::new(
            Url::parse(&format!(
                "http://user:secret-password@127.0.0.1:{closed_port}/"
            ))
            .unwrap(),
            FeedbackSender::new(&[]),
            TestLogger::stdout(),
            None,
        )
        .unwrap();

        let error = ipfs_file_downloader.check_kubo_rpc_api().await.unwrap_err();

        assert!(
            error.to_string().contains("Cannot reach the Kubo RPC API"),
            "unexpected error: {error:?}"
        );
        assert!(
            !format!("{error:?}").contains("secret-password"),
            "credentials leaked: {error:?}"
        );
    }

    #[tokio::test]
    async fn kubo_rpc_api_check_fails_when_kubo_rpc_api_does_not_answer_in_time() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path("/api/v0/version");
            then.delay(Duration::from_millis(100))
                .status(200)
                .json_body(serde_json::json!({"Version": "0.43.1"}));
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]))
            .with_kubo_rpc_api_check_timeout(Duration::from_millis(10));

        let error = ipfs_file_downloader.check_kubo_rpc_api().await.unwrap_err();

        assert!(
            error.to_string().contains("did not answer within"),
            "unexpected error: {error:?}"
        );
    }

    #[tokio::test]
    async fn kubo_rpc_api_check_fails_when_kubo_rpc_api_refuses_the_authentication() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST).path("/api/v0/version");
            then.status(403).body("Kubo RPC Access Denied");
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]));

        let error = ipfs_file_downloader.check_kubo_rpc_api().await.unwrap_err();

        assert!(
            error.to_string().contains("refused the authentication"),
            "unexpected error: {error:?}"
        );
    }

    #[tokio::test]
    async fn cat_does_not_apply_timeout() {
        let target_dir = temp_dir_create!();
        let ipfs_path = "ipfs://QmRoiDvkuGRg4tjWabNp4Y5jxbUS8FFNFn9pDopqfbtfW2/00007.tar.zst";

        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST)
                .path("/api/v0/files/stat")
                .query_param("arg", ipfs_path);
            then.status(200)
                .json_body(serde_json::json!({"Key": "bafkreidummy", "Size": 1}));
        });
        server.mock(|when, then| {
            when.method(POST).path("/api/v0/cat").query_param("arg", ipfs_path);
            then.delay(Duration::from_millis(100)).body(b"Hello, world!");
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]))
            .with_existence_check_timeouts(vec![Duration::from_millis(10)]);

        ipfs_file_downloader
            .download_unpack(
                &FileDownloaderUri::FileUri(FileUri(ipfs_path.to_string())),
                0,
                &target_dir,
                None,
                DownloadEvent::Digest {
                    download_id: "id".to_string(),
                },
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn context_deadline_exceeded_is_not_mistaken_for_a_missing_file() {
        let target_dir = temp_dir_create!();
        let ipfs_path = "ipfs://QmRoiDvkuGRg4tjWabNp4Y5jxbUS8FFNFn9pDopqfbtfW2/fake-cardano-cli.sh";
        let server = MockServer::start();
        server.mock(|when, then| {
            when.method(POST)
                .path("/api/v0/files/stat")
                .query_param("arg", ipfs_path);
            then.status(500).json_body(serde_json::json!({
                "Message": "context deadline exceeded",
                "Code": 0,
                "Type": "error"
            }));
        });
        let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]));

        let error = ipfs_file_downloader
            .download_unpack(
                &FileDownloaderUri::FileUri(FileUri(ipfs_path.to_string())),
                0,
                &target_dir,
                None,
                DownloadEvent::Digest {
                    download_id: "id".to_string(),
                },
            )
            .await
            .unwrap_err();

        assert!(
            error.to_string().contains("Unhandled error"),
            "unexpected error: {error:?}"
        );
    }

    mod auth_token {
        use super::*;

        fn downloader_with_auth_token(server: &MockServer, token: &str) -> IpfsFileDownloader {
            IpfsFileDownloader::new(
                Url::parse(&server.base_url()).unwrap(),
                FeedbackSender::new(&[]),
                TestLogger::stdout(),
                Some(token.to_string()),
            )
            .unwrap()
        }

        #[tokio::test]
        async fn send_bearer_authorization_header_with_every_kubo_rpc_request() {
            let target_dir = temp_dir_create!();
            let content = "Hello, world!";
            let ipfs_path = "ipfs://QmDummyDirCid/00006.tar.zst";
            let server = MockServer::start();
            let version_mock = server.mock(|when, then| {
                when.method(POST)
                    .path("/api/v0/version")
                    .header("authorization", "Bearer my-token");
                then.status(200).json_body(serde_json::json!({"Version": "0.43.1"}));
            });
            let files_stat_mock = server.mock(|when, then| {
                when.method(POST)
                    .path("/api/v0/files/stat")
                    .header("authorization", "Bearer my-token");
                then.status(200)
                    .json_body(serde_json::json!({"Key": "bafkreidummy", "Size": content.len()}));
            });
            let cat_mock = server.mock(|when, then| {
                when.method(POST)
                    .path("/api/v0/cat")
                    .header("authorization", "Bearer my-token");
                then.status(200).body(content);
            });
            let ipfs_file_downloader = downloader_with_auth_token(&server, "my-token");

            ipfs_file_downloader.check_kubo_rpc_api().await.unwrap();
            ipfs_file_downloader
                .download_unpack(
                    &FileDownloaderUri::FileUri(FileUri(ipfs_path.to_string())),
                    0,
                    &target_dir,
                    None,
                    DownloadEvent::Digest {
                        download_id: "id".to_string(),
                    },
                )
                .await
                .unwrap();

            version_mock.assert();
            files_stat_mock.assert();
            cat_mock.assert();
        }

        #[tokio::test]
        async fn send_no_authorization_header_without_auth_token() {
            let server = MockServer::start();
            let version_mock = server.mock(|when, then| {
                when.method(POST)
                    .path("/api/v0/version")
                    .header_missing("authorization");
                then.status(200).json_body(serde_json::json!({"Version": "0.43.1"}));
            });
            let ipfs_file_downloader = downloader(&server, FeedbackSender::new(&[]));

            ipfs_file_downloader.check_kubo_rpc_api().await.unwrap();

            version_mock.assert();
        }

        #[tokio::test]
        async fn send_rpc_url_credentials_as_basic_authorization_header_without_auth_token() {
            let server = MockServer::start();
            let version_mock = server.mock(|when, then| {
                // Example from RFC 7617
                when.method(POST)
                    .path("/api/v0/version")
                    .header("authorization", "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
                then.status(200).json_body(serde_json::json!({"Version": "0.43.1"}));
            });
            let mut rpc_base_url = Url::parse(&server.base_url()).unwrap();
            rpc_base_url.set_username("Aladdin").unwrap();
            rpc_base_url.set_password(Some("open sesame")).unwrap();
            let ipfs_file_downloader = IpfsFileDownloader::new(
                rpc_base_url,
                FeedbackSender::new(&[]),
                TestLogger::stdout(),
                None,
            )
            .unwrap();

            ipfs_file_downloader.check_kubo_rpc_api().await.unwrap();

            version_mock.assert();
        }

        #[tokio::test]
        async fn rpc_url_credentials_take_precedence_over_auth_token() {
            let server = MockServer::start();
            let version_mock = server.mock(|when, then| {
                // Example from RFC 7617
                when.method(POST)
                    .path("/api/v0/version")
                    .header("authorization", "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
                then.status(200).json_body(serde_json::json!({"Version": "0.43.1"}));
            });
            let mut rpc_base_url = Url::parse(&server.base_url()).unwrap();
            rpc_base_url.set_username("Aladdin").unwrap();
            rpc_base_url.set_password(Some("open sesame")).unwrap();
            let ipfs_file_downloader = IpfsFileDownloader::new(
                rpc_base_url,
                FeedbackSender::new(&[]),
                TestLogger::stdout(),
                Some("my-token".to_string()),
            )
            .unwrap();

            ipfs_file_downloader.check_kubo_rpc_api().await.unwrap();

            version_mock.assert();
        }

        #[test]
        fn warn_that_auth_token_is_ignored_when_rpc_url_contains_credentials() {
            for rpc_base_url in [
                "http://user:secret-password@127.0.0.1:5001/",
                "http://user@127.0.0.1:5001/",
                "http://:secret-password@127.0.0.1:5001/",
            ] {
                let (logger, log_inspector) = TestLogger::memory();

                IpfsFileDownloader::new(
                    Url::parse(rpc_base_url).unwrap(),
                    FeedbackSender::new(&[]),
                    logger,
                    Some("my-token".to_string()),
                )
                .unwrap();

                assert!(
                    log_inspector.contains_log(
                        "WARN The IPFS RPC URL contains credentials, they take precedence"
                    ),
                    "missing warning for the RPC URL '{rpc_base_url}': {log_inspector}"
                );
                assert!(
                    !log_inspector.contains_log("secret-password")
                        && !log_inspector.contains_log("my-token"),
                    "secrets leaked: {log_inspector}"
                );
            }
        }

        #[test]
        fn creating_downloader_with_invalid_auth_token_fails_without_exposing_it() {
            let Err(error) = IpfsFileDownloader::new(
                Url::parse("http://127.0.0.1:5001/").unwrap(),
                FeedbackSender::new(&[]),
                TestLogger::stdout(),
                Some("invalid-token\n".to_string()),
            ) else {
                panic!("Creating the downloader should fail with a token containing a newline");
            };

            assert!(
                !format!("{error:?}").contains("invalid-token"),
                "auth token leaked: {error:?}"
            );
        }

        #[test]
        fn creating_downloader_fails_with_an_empty_auth_token() {
            let Err(error) = IpfsFileDownloader::new(
                Url::parse("http://127.0.0.1:5001/").unwrap(),
                FeedbackSender::new(&[]),
                TestLogger::stdout(),
                Some(String::new()),
            ) else {
                panic!("Creating the downloader should fail with an empty token");
            };

            assert!(
                error.to_string().contains("must not be empty"),
                "unexpected error: {error:?}"
            );
        }
    }
}
