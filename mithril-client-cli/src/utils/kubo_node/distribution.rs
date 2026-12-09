//! Pinned Kubo distribution downloaded by the client.
//!
//! The expected checksums are the SHA-256 digests computed by GitHub for the release assets
//! (displayed on the release page, and as the `digest` field of the GitHub API).
//!
//! # Update the Kubo version
//!
//! 1. Set the new version, then print the SHA-256 digests of the supported platforms assets:
//!
//!    ```sh
//!    KUBO_VERSION=vX.Y.Z
//!    curl -fsSL "https://api.github.com/repos/ipfs/kubo/releases/tags/$KUBO_VERSION" \
//!      | jq -r --arg filter '_(linux-amd64|linux-arm64|darwin-arm64)\.tar\.gz$|_windows-amd64\.zip$' \
//!        '.assets[] | select(.name | test($filter)) | "\(.digest | ltrimstr("sha256:"))  \(.name)"'
//!    ```
//!
//!    `curl -fsSL "https://api.github.com/..."` can be replaced with `gh api "repos/..."` to
//!    use an authenticated request.
//!
//! 2. (Optional) Download the archives and check them against both the GitHub digests and the
//!    `.sha512` files published by Kubo:
//!
//!    ```sh
//!    gh release download "$KUBO_VERSION" -R ipfs/kubo -D "kubo-$KUBO_VERSION" \
//!      -p "kubo_${KUBO_VERSION}_linux-amd64.tar.gz*" -p "kubo_${KUBO_VERSION}_linux-arm64.tar.gz*" \
//!      -p "kubo_${KUBO_VERSION}_darwin-arm64.tar.gz*" -p "kubo_${KUBO_VERSION}_windows-amd64.zip*"
//!    cd "kubo-$KUBO_VERSION" && sha512sum -c ./*.sha512 && sha256sum ./*.tar.gz ./*.zip
//!    ```
//!
//! 3. Update [KUBO_VERSION] and the checksums in [KuboDistribution::for_platform] and in the
//!    tests of this module.

use anyhow::anyhow;

use mithril_client::MithrilResult;

/// Owner of the GitHub repository of Kubo
pub const KUBO_GITHUB_OWNER: &str = "ipfs";

/// Name of the GitHub repository of Kubo
pub const KUBO_GITHUB_REPOSITORY: &str = "kubo";

/// Pinned version of Kubo downloaded by the client
pub const KUBO_VERSION: &str = "v0.43.2";

/// Kubo release archive for a platform, at the pinned [KUBO_VERSION]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KuboDistribution {
    /// Name of the release asset, e.g. `kubo_v0.43.2_linux-amd64.tar.gz`
    pub asset_name: String,
    /// Expected SHA-256 of the release asset, hex encoded
    pub sha256: String,
    /// Path of the Kubo binary inside the unpacked release asset
    pub binary_path_in_archive: &'static str,
}

impl KuboDistribution {
    /// Get the Kubo distribution of the given platform.
    ///
    /// `os` and `arch` follow the values of [std::env::consts::OS] and [std::env::consts::ARCH].
    pub fn for_platform(os: &str, arch: &str) -> MithrilResult<Self> {
        // SHA-256 digests computed by GitHub for the release assets (see the module documentation)
        let (kubo_platform, extension, sha256) = match (os, arch) {
            ("linux", "x86_64") => (
                "linux-amd64",
                "tar.gz",
                "94b3199660350530438be8bebf51e1e995d0bfae57184294c2f35b9a128378ca",
            ),
            ("linux", "aarch64") => (
                "linux-arm64",
                "tar.gz",
                "5a9115f2d2ce64c60c3a9d0743c3e47d723bcd9b0fff76af730eab0b49c0be62",
            ),
            ("macos", "aarch64") => (
                "darwin-arm64",
                "tar.gz",
                "62a0d2cdfdc831bb9e21b89d8d6c7cd1f3187ab42efc8a359482e7d9be75679a",
            ),
            ("windows", "x86_64") => (
                "windows-amd64",
                "zip",
                "cca66dedb6bd80d5d6c7ca6b08e574f3a9c74a0f7057f8ddf18f2bb7b073f59f",
            ),
            _ => {
                return Err(anyhow!(
                    "Unsupported platform for the managed Kubo node: os='{os}', arch='{arch}'"
                ));
            }
        };

        Ok(Self {
            asset_name: format!("kubo_{KUBO_VERSION}_{kubo_platform}.{extension}"),
            sha256: sha256.to_string(),
            binary_path_in_archive: if os == "windows" {
                "kubo/ipfs.exe"
            } else {
                "kubo/ipfs"
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_amd64() {
        let distribution = KuboDistribution::for_platform("linux", "x86_64").unwrap();

        assert_eq!(
            KuboDistribution {
                asset_name: "kubo_v0.43.2_linux-amd64.tar.gz".to_string(),
                sha256: "94b3199660350530438be8bebf51e1e995d0bfae57184294c2f35b9a128378ca"
                    .to_string(),
                binary_path_in_archive: "kubo/ipfs",
            },
            distribution
        );
    }

    #[test]
    fn linux_arm64() {
        let distribution = KuboDistribution::for_platform("linux", "aarch64").unwrap();

        assert_eq!(
            KuboDistribution {
                asset_name: "kubo_v0.43.2_linux-arm64.tar.gz".to_string(),
                sha256: "5a9115f2d2ce64c60c3a9d0743c3e47d723bcd9b0fff76af730eab0b49c0be62"
                    .to_string(),
                binary_path_in_archive: "kubo/ipfs",
            },
            distribution
        );
    }

    #[test]
    fn macos_arm64() {
        let distribution = KuboDistribution::for_platform("macos", "aarch64").unwrap();

        assert_eq!(
            KuboDistribution {
                asset_name: "kubo_v0.43.2_darwin-arm64.tar.gz".to_string(),
                sha256: "62a0d2cdfdc831bb9e21b89d8d6c7cd1f3187ab42efc8a359482e7d9be75679a"
                    .to_string(),
                binary_path_in_archive: "kubo/ipfs",
            },
            distribution
        );
    }

    #[test]
    fn windows_amd64() {
        let distribution = KuboDistribution::for_platform("windows", "x86_64").unwrap();

        assert_eq!(
            KuboDistribution {
                asset_name: "kubo_v0.43.2_windows-amd64.zip".to_string(),
                sha256: "cca66dedb6bd80d5d6c7ca6b08e574f3a9c74a0f7057f8ddf18f2bb7b073f59f"
                    .to_string(),
                binary_path_in_archive: "kubo/ipfs.exe",
            },
            distribution
        );
    }

    #[test]
    fn fails_for_unsupported_platforms() {
        for (os, arch) in [
            ("macos", "x86_64"),
            ("windows", "aarch64"),
            ("freebsd", "x86_64"),
            ("linux", "riscv64"),
        ] {
            KuboDistribution::for_platform(os, arch)
                .expect_err(&format!("Should fail for os='{os}', arch='{arch}'"));
        }
    }
}
