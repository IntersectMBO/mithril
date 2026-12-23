//! test cli runner

use async_trait::async_trait;

use mithril_common::StdResult;

use crate::chain_observer::CliRunner;

pub(crate) mod test_expected {

    pub(crate) mod launch_era {
        pub(crate) const ERA: &str = "Conway";
    }
    pub(crate) mod launch_epoch {
        use mithril_common::entities::Epoch;

        pub(crate) const EPOCH: Epoch = Epoch(120);
    }
    pub(crate) mod launch_chain_point {
        use mithril_common::entities::{BlockNumber, SlotNumber};

        pub(crate) const SLOT_NUMBER: SlotNumber = SlotNumber(25886617);
        pub(crate) const BLOCK_NUMBER: BlockNumber = BlockNumber(1270276);
        pub(crate) const BLOCK_HASH: &str =
            "7383b17d7b05b0953cf0649abff60173995eb9febe556889333e20e1e5b7ca84";
    }
    pub(crate) mod launch_utxo {
        pub(crate) const BYTES: &str = "5b0a20207b0a20202020226e616d65223a20227468616c6573222c0a202020202265706f6368223a203132330a20207d2c0a20207b0a20202020226e616d65223a20227079746861676f726173222c0a202020202265706f6368223a206e756c6c0a20207d0a5d0a";
    }
    pub(crate) mod launch_kes_period {
        pub(crate) const SLOTS_PER_KES_PERIOD: u64 = 10000;
    }
}

/// CLI fixture for observer tests.
pub(crate) struct TestCliRunner;

#[async_trait]
impl CliRunner for TestCliRunner {
    /// launches a UTxO.
    async fn launch_utxo(&self, _address: &str) -> StdResult<String> {
        let output = format!(
            r#"
{{
    "1fd4d3e131afe3c8b212772a3f3083d2fbc6b2a7b20e54e4ff08e001598818d8#0": {{
        "address": "addr_test1vpcr3he05gemue6eyy0c9clajqnnww8aa2l3jszjdlszjhq093qrn",
        "datum": null,
        "inlineDatum": {{
            "constructor": 0,
            "fields": [
                {{
                    "bytes": "{}"
                }}
            ]
        }},
        "inlineDatumhash": "b97cbaa0dc5b41864c83c2f625d9bc2a5f3e6b5cd5071c14a2090e630e188c80",
        "referenceScript": null,
        "value": {{
            "lovelace": 10000000
        }}
    }},
    "1fd4d3e131afe3c8b212772a3f3083d2fbc6b2a7b20e54e4ff08e001598818d8#1": {{
        "address": "addr_test1vpcr3he05gemue6eyy0c9clajqnnww8aa2l3jszjdlszjhq093qrn",
        "datum": null,
        "datumhash": null,
        "inlineDatum": null,
        "referenceScript": null,
        "value": {{
            "lovelace": 9989656678
        }}
    }}
}}
"#,
            test_expected::launch_utxo::BYTES
        );

        Ok(output)
    }

    /// launches the era info.
    async fn launch_era(&self) -> StdResult<String> {
        let output = format!(
            r#"
{{
    "era": "{}",
    "syncProgress": "100.00",
    "hash": "f6d1b8c328697c7a4a8e7f718c79510acbcd411ff4ca19401ded13534d45a38d",
    "epoch": 735,
    "slot": 0,
    "block": 0
}}"#,
            test_expected::launch_era::ERA
        );

        Ok(output)
    }

    /// launches the epoch info.
    async fn launch_epoch(&self) -> StdResult<String> {
        let output = format!(
            r#"
{{
    "era": "Alonzo",
    "syncProgress": "100.00",
    "hash": "f6d1b8c328697c7a4a8e7f718c79510acbcd411ff4ca19401ded13534d45a38d",
    "epoch": {},
    "slot": 0,
    "block": 0
}}"#,
            test_expected::launch_epoch::EPOCH
        );

        Ok(output)
    }

    /// launches the chain point info.
    async fn launch_chain_point(&self) -> StdResult<String> {
        let output = format!(
            r#"
{{
    "block": {},
    "epoch": 299,
    "era": "Conway",
    "hash": "{}",
    "slot": {},
    "slotInEpoch": 53017,
    "slotsToEpochEnd": 33383,
    "syncProgress": "100.00"
}}"#,
            test_expected::launch_chain_point::BLOCK_NUMBER,
            test_expected::launch_chain_point::BLOCK_HASH,
            test_expected::launch_chain_point::SLOT_NUMBER,
        );

        Ok(output)
    }

    /// launches the kes period.
    async fn launch_kes_period(&self) -> StdResult<(String, u64)> {
        let output = format!(
            r#"
{{
    "block": {},
    "epoch": 299,
    "era": "Conway",
    "hash": "{}",
    "slot": {},
    "slotInEpoch": 53017,
    "slotsToEpochEnd": 33383,
    "syncProgress": "100.00"
}}"#,
            test_expected::launch_chain_point::BLOCK_NUMBER,
            test_expected::launch_chain_point::BLOCK_HASH,
            test_expected::launch_chain_point::SLOT_NUMBER,
        );

        Ok((
            output,
            test_expected::launch_kes_period::SLOTS_PER_KES_PERIOD,
        ))
    }
}
