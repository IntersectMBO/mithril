mod extensions;

use std::sync::Arc;

use mithril_cardano_node_internal_database::{
    digesters::CardanoImmutableDigester, test::DummyCardanoDbBuilder,
};
use mithril_client::{
    AggregatorDiscoveryType, ClientBuilder, GenesisVerificationKey, MessageBuilder,
    cardano_database_client::{DownloadUnpackOptions, ImmutableFileRange},
    feedback::SlogFeedbackReceiver,
};
use mithril_common::{crypto_helper::ManifestSigner, test::double::fake_keys};

use crate::extensions::fake_aggregator::{
    CardanoDatabaseSnapshotV2Fixture, FakeAggregator, FakeCertificateVerifier,
};

#[tokio::test]
async fn cardano_db_snapshot_list_get_download_verify() {
    let work_dir = extensions::get_test_dir("cardano_db_snapshot_list_get_download_verify");
    let genesis_verification_key = fake_keys::genesis_verification_key()[0];
    let (ancillary_manifest_signing_key, ancillary_manifest_signer_verification_key) = {
        let signer = ManifestSigner::create_deterministic_signer();
        (signer.secret_key(), signer.verification_key())
    };
    let cardano_db_snapshot_hash =
        "5f2a9c0b7d3e4f1a8b6c5d4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a";
    let certificate_hash = "certificate_hash";
    let cardano_db = DummyCardanoDbBuilder::new("cardano_db_snapshot_list_get_download_verify_db")
        .with_immutables(&[0, 1, 2, 3, 4])
        .append_immutable_trio()
        .with_legacy_ledger_snapshots(&[437, 537, 637])
        .with_volatile_files(&["blocks-0.dat", "blocks-1.dat"])
        .build();
    let digester = CardanoImmutableDigester::new(None, extensions::test_logger());
    let range = 0..=4;
    let fake_aggregator = FakeAggregator::spawn_with_cardano_db_snapshot(
        CardanoDatabaseSnapshotV2Fixture {
            snapshot_hash: cardano_db_snapshot_hash,
            certificate_hash,
            range,
            ancillary_manifest_signing_key,
        },
        &cardano_db,
        &work_dir,
        digester,
    )
    .await;
    let client = ClientBuilder::new(AggregatorDiscoveryType::Url(
        fake_aggregator.server_root_url(),
    ))
    .set_genesis_verification_key(GenesisVerificationKey::JsonHex(
        genesis_verification_key.to_string(),
    ))
    .with_certificate_verifier(FakeCertificateVerifier::build_that_validate_any_certificate())
    .set_ancillary_verification_key(
        ancillary_manifest_signer_verification_key.to_json_hex().unwrap(),
    )
    .add_feedback_receiver(Arc::new(SlogFeedbackReceiver::new(
        extensions::test_logger(),
    )))
    .build()
    .expect("Should be able to create a Client");

    let cardano_db_snapshots = client
        .cardano_database_v2()
        .list()
        .await
        .expect("List CardanoDatabaseSnapshot should not fail");

    let last_hash = cardano_db_snapshots.first().unwrap().hash.as_ref();

    let cardano_db_snapshot = client
        .cardano_database_v2()
        .get(last_hash)
        .await
        .expect("Get CardanoDatabaseSnapshot should not fail ")
        .unwrap_or_else(|| panic!("A CardanoDatabaseSnapshot should exist for hash '{last_hash}'"));

    let certificate = client
        .certificate()
        .verify_chain(&cardano_db_snapshot.certificate_hash)
        .await
        .expect("Validating the chain should not fail");

    let unpacked_dir = work_dir.join("unpack");
    std::fs::create_dir(&unpacked_dir).unwrap();
    let immutable_file_range = ImmutableFileRange::From(2);
    let download_unpack_options = DownloadUnpackOptions {
        include_ancillary: true,
        ..DownloadUnpackOptions::default()
    };

    client
        .cardano_database_v2()
        .download_unpack(
            &cardano_db_snapshot,
            &immutable_file_range,
            &unpacked_dir,
            download_unpack_options,
        )
        .await
        .expect("download/unpack cardano db snapshot should not fail");

    let full_restoration = immutable_file_range == ImmutableFileRange::Full;
    let include_ancillary = download_unpack_options.include_ancillary;
    let number_of_immutable_files_restored =
        immutable_file_range.length(cardano_db_snapshot.beacon.immutable_file_number);
    client
        .cardano_database_v2()
        .add_statistics(
            full_restoration,
            include_ancillary,
            number_of_immutable_files_restored,
        )
        .await
        .expect("add_statistics should not fail");
    let last_api_calls = fake_aggregator.get_latest_calls(3).await;
    assert!(
        last_api_calls
            .contains(&"/statistics/cardano-database/ancillary-files-restored".to_string())
    );
    assert!(
        last_api_calls.contains(&"/statistics/cardano-database/partial-restoration".to_string())
    );
    assert!(
        last_api_calls
            .contains(&"/statistics/cardano-database/immutable-files-restored".to_string())
    );

    let verified_digests = client
        .cardano_database_v2()
        .download_and_verify_digests(&certificate, &cardano_db_snapshot)
        .await
        .unwrap();

    let merkle_proof = client
        .cardano_database_v2()
        .verify_cardano_database(
            &certificate,
            &cardano_db_snapshot,
            &immutable_file_range,
            false,
            &unpacked_dir,
            &verified_digests,
        )
        .await
        .unwrap();

    let message = MessageBuilder::new()
        .compute_cardano_database_message(&certificate, &merkle_proof)
        .await
        .expect("Computing cardano database snapshot message should not fail");

    assert!(
        certificate.match_message(&message),
        "Certificate and message did not match:\ncertificate_message: '{}'\n computed_message: '{}'",
        certificate.signed_message,
        message.compute_hash()
    );
}
