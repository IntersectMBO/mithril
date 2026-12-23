use std::path::{Path, PathBuf};

use anyhow::Context;
use config::{Config, File, FileFormat};
use serde::Deserialize;

use crate::StdResult;

/// Node configuration file (ie: `configuration.yml`), only the keys used by the discovery
///
/// The file is either in JSON or in YAML, whatever its name, and in one of the two layouts read
/// by the node:
/// - the legacy layout, where the keys are at the top level,
/// - the version 2 layout (`"Version": 2`, `cardano-node` 11.2 and later), where the keys are
///   grouped by section under `Configuration`, the genesis files under `Configuration.Protocol`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "RawCardanoConfiguration")]
pub(crate) struct CardanoConfiguration {
    /// Path of the Shelley genesis file, relative to the directory of the configuration file
    pub shelley_genesis_file: Option<String>,
}

/// Keys of a node configuration in both layouts, merged into a [CardanoConfiguration]
#[derive(Deserialize)]
struct RawCardanoConfiguration {
    /// Legacy layout
    #[serde(rename = "ShelleyGenesisFile")]
    shelley_genesis_file: Option<String>,
    /// Version 2 layout
    #[serde(rename = "Configuration")]
    configuration: Option<RawConfigurationSections>,
}

#[derive(Deserialize)]
struct RawConfigurationSections {
    #[serde(rename = "Protocol")]
    protocol: Option<RawProtocolSection>,
}

#[derive(Deserialize)]
struct RawProtocolSection {
    #[serde(rename = "ShelleyGenesisFile")]
    shelley_genesis_file: Option<String>,
}

impl From<RawCardanoConfiguration> for CardanoConfiguration {
    fn from(raw: RawCardanoConfiguration) -> Self {
        let version_2_shelley_genesis_file = raw
            .configuration
            .and_then(|sections| sections.protocol)
            .and_then(|protocol| protocol.shelley_genesis_file);

        Self {
            shelley_genesis_file: raw.shelley_genesis_file.or(version_2_shelley_genesis_file),
        }
    }
}

impl CardanoConfiguration {
    /// Parse the content of a node configuration file, in JSON or in YAML
    pub fn parse(content: &str) -> StdResult<Self> {
        if let Ok(configuration) = serde_json::from_str(content) {
            return Ok(configuration);
        }

        Config::builder()
            .add_source(File::from_str(content, FileFormat::Yaml))
            .build()
            .and_then(Config::try_deserialize)
            .context("The node configuration is neither a valid JSON nor a valid YAML")
    }

    /// Path of the Shelley genesis file, resolved like the node does: against the directory of
    /// the configuration file
    pub fn shelley_genesis_path(&self, config_file: &Path) -> Option<PathBuf> {
        let genesis_file = Path::new(self.shelley_genesis_file.as_deref()?);

        Some(match config_file.parent() {
            Some(config_dir) => config_dir.join(genesis_file),
            None => genesis_file.to_path_buf(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_yaml_configuration() {
        let configuration = CardanoConfiguration::parse(
            r#"
                AlonzoGenesisFile: alonzo/genesis.json
                ByronGenesisFile: byron/genesis.json
                ShelleyGenesisFile: shelley/genesis.json
            "#,
        )
        .unwrap();

        assert_eq!(
            Some("shelley/genesis.json".to_string()),
            configuration.shelley_genesis_file
        );
    }

    #[test]
    fn parses_a_json_configuration() {
        let configuration = CardanoConfiguration::parse(
            r#"{
                "AlonzoGenesisFile": "alonzo/genesis.json",
                "ByronGenesisFile": "byron/genesis.json",
                "ShelleyGenesisFile": "shelley/genesis.json"
            }"#,
        )
        .unwrap();

        assert_eq!(
            Some("shelley/genesis.json".to_string()),
            configuration.shelley_genesis_file
        );
    }

    #[test]
    fn parses_a_version_2_json_configuration() {
        // Layout of the configurations shipped with `cardano-node` 11.2
        let configuration = CardanoConfiguration::parse(
            r#"{
                "$schema": "https://raw.githubusercontent.com/IntersectMBO/cardano-config/v2/schemas/config.schema.json",
                "Configuration": {
                    "Consensus": { "ConsensusMode": "GenesisMode" },
                    "Protocol": {
                        "AlonzoGenesisFile": "alonzo-genesis.json",
                        "ShelleyGenesisFile": "shelley-genesis.json",
                        "ShelleyGenesisHash": "363498d1024f84bb39d3fa9593ce391483cb40d479b87233f868d6e57c3a400d"
                    },
                    "Storage": {}
                },
                "MinNodeVersion": "11.2.0",
                "Version": 2
            }"#,
        )
        .unwrap();

        assert_eq!(
            Some("shelley-genesis.json".to_string()),
            configuration.shelley_genesis_file
        );
    }

    #[test]
    fn parses_a_version_2_yaml_configuration() {
        let configuration = CardanoConfiguration::parse(
            r#"
                Configuration:
                  Protocol:
                    ShelleyGenesisFile: shelley/genesis.json
                Version: 2
            "#,
        )
        .unwrap();

        assert_eq!(
            Some("shelley/genesis.json".to_string()),
            configuration.shelley_genesis_file
        );
    }

    #[test]
    fn leaves_the_shelley_genesis_file_unknown_when_absent_from_a_version_2_configuration() {
        let configuration =
            CardanoConfiguration::parse(r#"{ "Configuration": { "Storage": {} }, "Version": 2 }"#)
                .unwrap();

        assert_eq!(CardanoConfiguration::default(), configuration);
    }

    #[test]
    fn leaves_the_shelley_genesis_file_unknown_when_absent() {
        let configuration = CardanoConfiguration::parse("Protocol: Cardano").unwrap();

        assert_eq!(CardanoConfiguration::default(), configuration);
    }

    #[test]
    fn fails_on_a_content_that_is_neither_json_nor_yaml() {
        let result = CardanoConfiguration::parse("{ not: [valid");

        assert!(result.is_err(), "Expected Err, got {result:?}");
    }

    #[test]
    fn fails_on_a_content_that_is_not_a_map() {
        let result = CardanoConfiguration::parse("- a\n- list");

        assert!(result.is_err(), "Expected Err, got {result:?}");
    }

    fn with_genesis(path: &str) -> CardanoConfiguration {
        CardanoConfiguration {
            shelley_genesis_file: Some(path.to_string()),
        }
    }

    #[test]
    fn resolves_a_relative_genesis_path_against_the_configuration_directory() {
        let path = with_genesis("shelley/genesis.json")
            .shelley_genesis_path(Path::new("/opt/cardano/configuration.yml"));

        assert_eq!(
            Some(PathBuf::from("/opt/cardano/shelley/genesis.json")),
            path
        );
    }

    #[test]
    fn keeps_an_absolute_genesis_path() {
        let path = with_genesis("/etc/cardano/shelley-genesis.json")
            .shelley_genesis_path(Path::new("/opt/cardano/configuration.yml"));

        assert_eq!(
            Some(PathBuf::from("/etc/cardano/shelley-genesis.json")),
            path
        );
    }

    #[test]
    fn keeps_a_relative_genesis_path_when_the_configuration_path_has_no_directory() {
        let path = with_genesis("shelley/genesis.json")
            .shelley_genesis_path(Path::new("configuration.yml"));

        assert_eq!(Some(PathBuf::from("shelley/genesis.json")), path);
    }

    #[test]
    fn has_no_genesis_path_when_the_genesis_file_is_unknown() {
        let path = CardanoConfiguration::default()
            .shelley_genesis_path(Path::new("/opt/cardano/configuration.yml"));

        assert_eq!(None, path);
    }
}
