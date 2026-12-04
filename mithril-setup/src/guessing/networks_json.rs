//! Structure of `networks.json`, only the keys used by the guessing
//!
//! Shared with the build script, so that the build rejects a `networks.json` that the parser of
//! `MithrilNetworks` would reject at runtime. It only depends on `std` and `serde`.

use std::collections::BTreeMap;

use serde::Deserialize;

/// A Cardano network of `networks.json`, only the keys used by the guessing
#[derive(Debug, Deserialize)]
pub(super) struct CardanoNetworkEntry {
    #[serde(rename = "dmq-minimum-version")]
    pub(super) dmq_minimum_version: Option<String>,
    #[serde(rename = "mithril-networks", default)]
    pub(super) mithril_networks: Vec<BTreeMap<String, MithrilNetworkEntry>>,
}

/// A Mithril network of `networks.json`, only the keys used by the guessing
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct MithrilNetworkEntry {
    #[serde(default)]
    pub(super) aggregators: Vec<AggregatorEntry>,
    pub(super) era_reader: Option<ReaderAdapterEntry>,
    pub(super) protocol_configuration_reader: Option<ReaderAdapterEntry>,
}

/// A reader adapter of `networks.json`, only its type: its configuration is given apart
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct ReaderAdapterEntry {
    pub(super) adapter_type: String,
}

/// An aggregator of `networks.json`
#[derive(Debug, Deserialize)]
pub(super) struct AggregatorEntry {
    pub(super) url: String,
}
