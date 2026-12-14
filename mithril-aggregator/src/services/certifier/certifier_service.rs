use anyhow::Context;
use async_trait::async_trait;
use chrono::Utc;
use slog::{Logger, debug, info, trace, warn};
use std::sync::Arc;

use mithril_common::certificate_chain::CertificateVerifier;
#[cfg(feature = "snark")]
use mithril_common::crypto_helper::GenesisVerifier;
use mithril_common::crypto_helper::PROTOCOL_VERSION;
use mithril_common::entities::{
    Certificate, CertificateMetadata, CertificateSignature, Epoch, ProtocolMessage,
    SignedEntityType, SingleSignature, StakeDistributionParty,
};
use mithril_common::logging::LoggerExtensions;
use mithril_common::protocol::{
    MultiSignatureWithAncillaryData, ToMessage, build_ancillary_proof_input,
};
use mithril_common::{CardanoNetwork, StdResult};

use crate::MultiSigner;
use crate::database::record::{OpenMessageRecord, OpenMessageWithSingleSignaturesRecord};
use crate::database::repository::{
    CertificateRepository, OpenMessageRepository, SingleSignatureRepository,
};
use crate::dependency_injection::EpochServiceWrapper;
use crate::entities::{CertificateEpochGap, OpenMessage};
use crate::services::{CertifierService, CertifierServiceError, SignatureRegistrationStatus};

/// Mithril CertifierService implementation
pub struct MithrilCertifierService {
    network: CardanoNetwork,
    open_message_repository: Arc<OpenMessageRepository>,
    single_signature_repository: Arc<SingleSignatureRepository>,
    certificate_repository: Arc<CertificateRepository>,
    certificate_verifier: Arc<dyn CertificateVerifier>,
    #[cfg(feature = "snark")]
    genesis_verifier: Arc<GenesisVerifier>,
    multi_signer: Arc<dyn MultiSigner>,
    epoch_service: EpochServiceWrapper,
    logger: Logger,
}

impl MithrilCertifierService {
    /// instantiate the service
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        network: CardanoNetwork,
        open_message_repository: Arc<OpenMessageRepository>,
        single_signature_repository: Arc<SingleSignatureRepository>,
        certificate_repository: Arc<CertificateRepository>,
        certificate_verifier: Arc<dyn CertificateVerifier>,
        #[cfg(feature = "snark")] genesis_verifier: Arc<GenesisVerifier>,
        multi_signer: Arc<dyn MultiSigner>,
        epoch_service: EpochServiceWrapper,
        logger: Logger,
    ) -> Self {
        Self {
            network,
            open_message_repository,
            single_signature_repository,
            certificate_repository,
            multi_signer,
            certificate_verifier,
            #[cfg(feature = "snark")]
            genesis_verifier,
            epoch_service,
            logger: logger.new_with_component_name::<Self>(),
        }
    }

    async fn get_open_message_record(
        &self,
        signed_entity_type: &SignedEntityType,
    ) -> StdResult<Option<OpenMessageWithSingleSignaturesRecord>> {
        debug!(
            self.logger,
            ">> get_open_message_record(signed_entity_type: {signed_entity_type:?})"
        );

        let open_message_with_single_signatures = self
            .open_message_repository
            .get_open_message_with_single_signatures(signed_entity_type)
            .await
            .with_context(|| format!("Certifier can not get open message with single signatures for signed entity type: '{signed_entity_type}'"))?;

        Ok(open_message_with_single_signatures)
    }
}

#[async_trait]
impl CertifierService for MithrilCertifierService {
    async fn inform_epoch(&self, epoch: Epoch) -> StdResult<()> {
        debug!(self.logger, ">> inform_epoch(epoch: {epoch:?})");
        let nb = self
            .open_message_repository
            .clean_epoch(epoch)
            .await
            .with_context(|| {
                format!("Certifier can not clean open messages from epoch '{epoch}'")
            })?;
        info!(
            self.logger,
            "Informed of a new Epoch: {epoch:?}. Cleaned {nb} open messages along with their single signatures."
        );

        Ok(())
    }

    async fn register_single_signature(
        &self,
        signed_entity_type: &SignedEntityType,
        signature: &SingleSignature,
    ) -> StdResult<SignatureRegistrationStatus> {
        debug!(
            self.logger,
            ">> register_single_signature(signed_entity_type: {signed_entity_type:?}, single_signature: {signature:?}"
        );
        trace!(self.logger, ">> register_single_signature"; "complete_single_signature" => #?signature);

        let open_message = self
            .get_open_message_record(signed_entity_type)
            .await
            .with_context(|| format!("CertifierService can not get open message record for signed_entity_type: '{signed_entity_type}'"))?
            .ok_or_else(|| {
                warn!(
                    self.logger, "register_single_signature: OpenMessage not found for type {signed_entity_type:?}";
                    "party_id" => &signature.party_id
                );
                CertifierServiceError::NotFound(signed_entity_type.clone())
            })?;

        if open_message.is_certified {
            if open_message.contains_signature_from(&signature.party_id) {
                debug!(
                    self.logger,
                    "register_single_signature: open message {signed_entity_type:?} is already certified with a single signature of this party.";
                    "party_id" => &signature.party_id
                );

                return Ok(SignatureRegistrationStatus::AlreadyIncluded);
            }

            warn!(
                self.logger,
                "register_single_signature: open message {signed_entity_type:?} is already certified, cannot register single signature.";
                "party_id" => &signature.party_id
            );

            return Err(CertifierServiceError::AlreadyCertified(signed_entity_type.clone()).into());
        }

        if open_message.is_expired {
            warn!(
                self.logger,
                "register_single_signature: open message {signed_entity_type:?} has expired, cannot register single signature.";
                "party_id" => &signature.party_id
            );

            return Err(CertifierServiceError::Expired(signed_entity_type.clone()).into());
        }

        self.multi_signer
            .verify_single_signature(&open_message.protocol_message.to_message(), signature)
            .await
            .map_err(|err| {
                CertifierServiceError::InvalidSingleSignature(
                    signed_entity_type.clone(),
                    signature.party_id.clone(),
                    err,
                )
            })?;

        let single_signature = self
            .single_signature_repository
            .create_single_signature(signature, &open_message.clone().into())
            .await
            .with_context(|| format!("Certifier can not create the single signature from single_signature: '{signature:?}', open_message: '{open_message:?}'"))?;
        info!(
            self.logger,
            "register_single_signature: created pool '{}' single signature for {signed_entity_type:?}.",
            single_signature.signer_id
        );
        debug!(
            self.logger,
            "register_single_signature: created single signature for open message ID='{}'.",
            single_signature.open_message_id
        );

        Ok(SignatureRegistrationStatus::Registered)
    }

    async fn create_open_message(
        &self,
        signed_entity_type: &SignedEntityType,
        protocol_message: &ProtocolMessage,
    ) -> StdResult<OpenMessage> {
        debug!(
            self.logger, ">> create_open_message(signed_entity_type: {signed_entity_type:?})";
            "protocol_message" => ?protocol_message
        );
        let open_message = self
            .open_message_repository
            .create_open_message(
                signed_entity_type.get_epoch_when_signed_entity_type_is_signed(),
                signed_entity_type,
                protocol_message,
            )
            .await
            .with_context(|| {
                format!(
                    "Certifier can not create open message from protocol_message: '{:?}, epoch: '{}''",
                    protocol_message,
                    signed_entity_type.get_epoch_when_signed_entity_type_is_signed()
                )
            })?;
        info!(
            self.logger,
            "create_open_message: created open message for {signed_entity_type:?}"
        );
        debug!(
            self.logger,
            "create_open_message: created open message ID='{}'", open_message.open_message_id
        );

        Ok(open_message.into())
    }

    async fn get_open_message(
        &self,
        signed_entity_type: &SignedEntityType,
    ) -> StdResult<Option<OpenMessage>> {
        debug!(
            self.logger,
            ">> get_open_message(signed_entity_type: {signed_entity_type:?})"
        );

        let open_message = self
            .open_message_repository
            .get_open_message_with_single_signatures(signed_entity_type)
            .await
            .with_context(|| format!("Certifier can not get open message with single signatures for signed entity type: '{signed_entity_type}'"))?
            .map(|record| record.into());

        Ok(open_message)
    }

    async fn mark_open_message_if_expired(
        &self,
        signed_entity_type: &SignedEntityType,
    ) -> StdResult<Option<OpenMessage>> {
        debug!(self.logger, ">> mark_open_message_if_expired");

        let mut open_message_record = self
            .open_message_repository
            .get_expired_open_message(signed_entity_type)
            .await
            .with_context(|| "Certifier can not get expired open messages")?;
        if let Some(open_message_record) = open_message_record.as_mut() {
            open_message_record.is_expired = true;
            self.open_message_repository
                .update_open_message(open_message_record)
                .await
                .with_context(|| "Certifier can not update open message to mark it as expired")?;
        }

        Ok(open_message_record.map(|record| record.into()))
    }

    async fn create_certificate(
        &self,
        signed_entity_type: &SignedEntityType,
    ) -> StdResult<Option<Certificate>> {
        debug!(
            self.logger,
            ">> create_certificate(signed_entity_type: {signed_entity_type:?})"
        );
        let open_message_record = self
            .get_open_message_record(signed_entity_type)
            .await?
            .ok_or_else(|| {
                warn!(
                    self.logger,
                    "create_certificate: OpenMessage not found for type {signed_entity_type:?}."
                );
                CertifierServiceError::NotFound(signed_entity_type.clone())
            })?;
        let open_message: OpenMessage = open_message_record.clone().into();

        if open_message.is_certified {
            warn!(
                self.logger,
                "create_certificate: open message {signed_entity_type:?} is already certified, cannot create certificate."
            );

            return Err(CertifierServiceError::AlreadyCertified(signed_entity_type.clone()).into());
        }

        if open_message.is_expired {
            warn!(
                self.logger,
                "create_certificate: open message {signed_entity_type:?} is expired, cannot create certificate."
            );

            return Err(CertifierServiceError::Expired(signed_entity_type.clone()).into());
        }

        let aggregate_signature_type = self.multi_signer.aggregate_signature_type();
        let parent_certificate = self
            .certificate_repository
            .get_master_certificate_for_epoch_matching(open_message.epoch, |certificate| {
                certificate.has_compatible_aggregate_signature(aggregate_signature_type)
            })
            .await
            .with_context(|| {
                format!(
                    "Certifier can not get leader certificate for epoch: '{}'",
                    open_message.epoch
                )
            })?
            .ok_or_else(|| Box::new(CertifierServiceError::NoParentCertificateFound))?;
        let genesis_certificate = self
            .certificate_repository
            .get_latest_genesis_certificate::<Certificate>()
            .await
            .with_context(|| "Certifier can not get the latest genesis certificate")?
            .ok_or_else(|| Box::new(CertifierServiceError::NoGenesisCertificateFound))?;
        let ancillary_input = build_ancillary_proof_input(
            &genesis_certificate,
            &parent_certificate,
            #[cfg(feature = "snark")]
            &open_message.protocol_message,
            #[cfg(feature = "snark")]
            self.genesis_verifier.to_schnorr_verification_key(),
        );

        let MultiSignatureWithAncillaryData {
            multi_signature,
            ancillary_prover_data,
            ancillary_verifier_data,
        } = match self
            .multi_signer
            .create_multi_signature(&open_message, ancillary_input)
            .await?
        {
            None => {
                debug!(
                    self.logger,
                    "create_certificate: No multi-signature could be created for open message {signed_entity_type:?}"
                );
                return Ok(None);
            }
            Some(multi_signature_with_ancillary_data) => {
                info!(
                    self.logger,
                    "create_certificate: multi-signature created for open message {signed_entity_type:?}"
                );
                multi_signature_with_ancillary_data
            }
        };

        let epoch_service = self.epoch_service.read().await;
        let signer_ids = open_message.get_signers_id();
        let signers = epoch_service
            .current_signers_with_stake()?
            .clone()
            .into_iter()
            .filter(|signer| signer_ids.contains(&signer.party_id))
            .collect::<Vec<_>>();

        let protocol_version = PROTOCOL_VERSION.to_string();
        let initiated_at = open_message.created_at;
        let sealed_at = Utc::now();
        let metadata = CertificateMetadata::new(
            self.network,
            protocol_version,
            epoch_service.current_protocol_parameters()?.clone(),
            initiated_at,
            sealed_at,
            StakeDistributionParty::from_signers(signers),
        );
        let parent_certificate_hash = parent_certificate.hash;

        let certificate = Certificate::try_new(
            parent_certificate_hash,
            open_message.epoch,
            metadata,
            open_message.protocol_message.clone(),
            epoch_service.current_aggregate_verification_key()?.clone(),
            CertificateSignature::MultiSignature(signed_entity_type.clone(), multi_signature),
            ancillary_prover_data,
            ancillary_verifier_data,
        )?;

        self.certificate_verifier
            .verify_certificate(&certificate)
            .await
            .with_context(|| {
                format!(
                    "CertificateVerifier can not verify certificate with hash: '{}'",
                    certificate.hash
                )
            })?;

        let certificate = self
            .certificate_repository
            .create_certificate(certificate)
            .await
            .with_context(|| {format!(
                "Certifier can not create certificate for signed entity type: '{signed_entity_type}'")
            })?;

        let mut open_message_certified: OpenMessageRecord = open_message_record.into();
        open_message_certified.is_certified = true;
        self.open_message_repository
            .update_open_message(&open_message_certified)
            .await
            .with_context(|| format!("Certifier can not update open message for signed entity type: '{signed_entity_type}'"))
            ?;

        Ok(Some(certificate))
    }

    async fn get_certificate_by_hash(&self, hash: &str) -> StdResult<Option<Certificate>> {
        self.certificate_repository.get_certificate(hash).await
    }

    async fn get_latest_certificates(&self, last_n: usize) -> StdResult<Vec<Certificate>> {
        self.certificate_repository
            .get_latest_certificates(last_n)
            .await
            .with_context(|| format!("Certifier can not get last '{last_n}' certificates"))
    }

    async fn verify_certificate_chain(&self, epoch: Epoch) -> StdResult<()> {
        if let Some(certificate) = self
            .certificate_repository
            .get_latest_certificates::<Certificate>(1)
            .await?
            .first()
        {
            if epoch.has_gap_with(&certificate.epoch) {
                return Err(CertificateEpochGap {
                    certificate_epoch: certificate.epoch,
                    current_epoch: epoch,
                }
                .into());
            }

            self.certificate_verifier
                .verify_certificate_chain(certificate.to_owned())
                .await
                .with_context(|| "CertificateVerifier can not verify certificate chain")?;

            Ok(())
        } else {
            Err(CertifierServiceError::NoGenesisCertificateFound.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Days};
    use std::path::PathBuf;
    use tokio::sync::RwLock;

    use mithril_cardano_node_chain::test::double::FakeChainObserver;
    use mithril_common::{
        AggregateSignatureType,
        crypto_helper::ProtocolMultiSignature,
        entities::{CardanoDbBeacon, ProtocolMessagePartKey, SupportedEra, TimePoint},
        temp_dir,
        test::{
            builder::{MithrilFixture, MithrilFixtureBuilder},
            double::{Dummy, fake_data, fake_keys},
        },
    };

    use crate::{
        ServeCommandConfiguration, dependency_injection::DependenciesBuilder,
        multi_signer::MockMultiSigner, services::FakeEpochService, test::TestLogger,
        test::double::mocks::MockCertificateVerifier,
    };

    use super::*;

    impl MithrilCertifierService {
        async fn from_deps(
            network: CardanoNetwork,
            mut dependency_builder: DependenciesBuilder,
        ) -> Self {
            let connection = dependency_builder.get_sqlite_connection().await.unwrap();
            let open_message_repository = Arc::new(OpenMessageRepository::new(connection.clone()));
            let single_signature_repository =
                Arc::new(SingleSignatureRepository::new(connection.clone()));
            let certificate_repository = Arc::new(CertificateRepository::new(connection));
            let certificate_verifier = dependency_builder.get_certificate_verifier().await.unwrap();
            #[cfg(feature = "snark")]
            let genesis_verifier = dependency_builder.get_genesis_verifier().await.unwrap();
            let multi_signer = dependency_builder.get_multi_signer().await.unwrap();
            let epoch_service = dependency_builder.get_epoch_service().await.unwrap();

            Self::new(
                network,
                open_message_repository,
                single_signature_repository,
                certificate_repository,
                certificate_verifier,
                #[cfg(feature = "snark")]
                genesis_verifier,
                multi_signer,
                epoch_service,
                TestLogger::stdout(),
            )
        }
    }

    /// Note: If current_epoch is provided the [EpochService] will be automatically initialized
    async fn setup_certifier_service(
        snapshot_directory: PathBuf,
        fixture: &MithrilFixture,
        current_epoch: Epoch,
    ) -> MithrilCertifierService {
        let configuration = ServeCommandConfiguration::new_sample(snapshot_directory);
        let mut dependency_builder =
            DependenciesBuilder::new_with_stdout_logger(Arc::new(configuration));
        dependency_builder.epoch_service = Some(Arc::new(RwLock::new(
            FakeEpochService::from_fixture(current_epoch, fixture),
        )));
        dependency_builder.chain_observer =
            Some(Arc::new(FakeChainObserver::new(Some(TimePoint {
                epoch: current_epoch,
                ..Dummy::dummy()
            }))));

        let dependency_manager =
            dependency_builder.build_serve_dependencies_container().await.unwrap();
        dependency_manager
            .init_state_from_fixture(fixture, current_epoch)
            .await;

        MithrilCertifierService::from_deps(fake_data::network(), dependency_builder).await
    }

    #[tokio::test]
    async fn should_clean_epoch_when_inform_epoch() {
        let beacon = CardanoDbBeacon::new(1, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let epoch = beacon.epoch;
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(5)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        certifier_service
            .create_open_message(&signed_entity_type, &protocol_message)
            .await
            .unwrap();
        certifier_service.inform_epoch(epoch + 1).await.unwrap();
        let open_message = certifier_service.get_open_message(&signed_entity_type).await.unwrap();
        assert!(open_message.is_none());
    }

    #[tokio::test]
    async fn should_mark_open_message_expired_when_exists() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        let mut open_message = certifier_service
            .open_message_repository
            .create_open_message(beacon.epoch, &signed_entity_type, &protocol_message)
            .await
            .unwrap();
        open_message.expires_at = Some(
            DateTime::parse_from_rfc3339("2000-01-19T13:43:05.618857482Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        certifier_service
            .open_message_repository
            .update_open_message(&open_message)
            .await
            .unwrap();

        let open_message = certifier_service
            .mark_open_message_if_expired(&signed_entity_type)
            .await
            .expect("mark_open_message_if_expired should not fail");
        assert!(open_message.is_some());
        assert!(open_message.unwrap().is_expired);
    }

    #[tokio::test]
    async fn should_not_mark_open_message_expired_when_does_not_expire() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        let mut open_message = certifier_service
            .open_message_repository
            .create_open_message(beacon.epoch, &signed_entity_type, &protocol_message)
            .await
            .unwrap();
        open_message.expires_at = None;
        certifier_service
            .open_message_repository
            .update_open_message(&open_message)
            .await
            .unwrap();

        let open_message = certifier_service
            .mark_open_message_if_expired(&signed_entity_type)
            .await
            .expect("mark_open_message_if_expired should not fail");
        assert!(open_message.is_none());
    }

    #[tokio::test]
    async fn should_not_mark_open_message_expired_when_has_not_expired_yet() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        let mut open_message = certifier_service
            .open_message_repository
            .create_open_message(beacon.epoch, &signed_entity_type, &protocol_message)
            .await
            .unwrap();
        open_message.expires_at = Some(Utc::now().checked_add_days(Days::new(1)).unwrap());
        certifier_service
            .open_message_repository
            .update_open_message(&open_message)
            .await
            .unwrap();

        let open_message = certifier_service
            .mark_open_message_if_expired(&signed_entity_type)
            .await
            .expect("mark_open_message_if_expired should not fail");
        assert!(open_message.is_none());
    }

    #[tokio::test]
    async fn should_register_valid_single_signature() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;

        certifier_service
            .create_open_message(&signed_entity_type, &protocol_message)
            .await
            .unwrap();

        let mut signatures = Vec::new();
        for signer_fixture in fixture.signers_fixture() {
            if let Some(signature) = signer_fixture.sign(&protocol_message) {
                signatures.push(signature);
            }
        }
        certifier_service
            .register_single_signature(&signed_entity_type, &signatures[0])
            .await
            .unwrap();
        let open_message = certifier_service
            .get_open_message(&signed_entity_type)
            .await
            .unwrap()
            .unwrap();
        assert!(!open_message.single_signatures.is_empty());
    }

    #[tokio::test]
    async fn should_not_register_invalid_single_signature() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let mut protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;

        certifier_service
            .create_open_message(&signed_entity_type, &protocol_message)
            .await
            .unwrap();

        protocol_message.set_message_part(
            ProtocolMessagePartKey::SnapshotDigest,
            "snapshot-digest-123".to_string(),
        );

        let mut signatures = Vec::new();
        for signer_fixture in fixture.signers_fixture() {
            if let Some(signature) = signer_fixture.sign(&protocol_message) {
                signatures.push(signature);
            }
        }
        let err = certifier_service
            .register_single_signature(&signed_entity_type, &signatures[0])
            .await
            .expect_err("register_single_signature should fail");

        assert!(
            matches!(
                err.downcast_ref::<CertifierServiceError>(),
                Some(CertifierServiceError::InvalidSingleSignature(..))
            ),
            "Expected CertifierServiceError::InvalidSingleSignature, got: '{err:?}'"
        );
    }

    #[tokio::test]
    async fn should_not_register_single_signature_for_certified_open_message() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        let mut open_message = certifier_service
            .open_message_repository
            .create_open_message(beacon.epoch, &signed_entity_type, &protocol_message)
            .await
            .unwrap();
        open_message.is_certified = true;
        certifier_service
            .open_message_repository
            .update_open_message(&open_message)
            .await
            .unwrap();

        let mut signatures = Vec::new();
        for signer_fixture in fixture.signers_fixture() {
            if let Some(signature) = signer_fixture.sign(&protocol_message) {
                signatures.push(signature);
            }
        }
        let err = certifier_service
            .register_single_signature(&signed_entity_type, &signatures[0])
            .await
            .expect_err("register_single_signature should fail");

        assert!(
            matches!(
                err.downcast_ref::<CertifierServiceError>(),
                Some(CertifierServiceError::AlreadyCertified(..))
            ),
            "Expected CertifierServiceError::AlreadyCertified, got: '{err:?}'"
        );
    }

    #[tokio::test]
    async fn should_return_already_included_when_registering_again_a_single_signature_of_a_certified_open_message()
     {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        certifier_service
            .create_open_message(&signed_entity_type, &protocol_message)
            .await
            .unwrap();

        let mut signatures = Vec::new();
        for signer_fixture in fixture.signers_fixture() {
            if let Some(signature) = signer_fixture.sign(&protocol_message) {
                signatures.push(signature);
            }
        }
        certifier_service
            .register_single_signature(&signed_entity_type, &signatures[0])
            .await
            .unwrap();

        let mut open_message = certifier_service
            .open_message_repository
            .get_open_message(&signed_entity_type)
            .await
            .unwrap()
            .unwrap();
        open_message.is_certified = true;
        certifier_service
            .open_message_repository
            .update_open_message(&open_message)
            .await
            .unwrap();

        let status = certifier_service
            .register_single_signature(&signed_entity_type, &signatures[0])
            .await
            .unwrap();

        assert_eq!(SignatureRegistrationStatus::AlreadyIncluded, status);
    }

    #[tokio::test]
    async fn should_not_register_single_signature_for_expired_open_message() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(1)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        let mut open_message = certifier_service
            .open_message_repository
            .create_open_message(beacon.epoch, &signed_entity_type, &protocol_message)
            .await
            .unwrap();
        open_message.is_expired = true;
        certifier_service
            .open_message_repository
            .update_open_message(&open_message)
            .await
            .unwrap();

        let mut signatures = Vec::new();
        for signer_fixture in fixture.signers_fixture() {
            if let Some(signature) = signer_fixture.sign(&protocol_message) {
                signatures.push(signature);
            }
        }
        certifier_service
            .register_single_signature(&signed_entity_type, &signatures[0])
            .await
            .expect_err("register_single_signature should fail");
    }

    #[tokio::test]
    async fn should_create_certificate_when_multi_signature_produced() {
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let mut protocol_message = ProtocolMessage::new();
        protocol_message.set_message_part(ProtocolMessagePartKey::CurrentEpoch, "3".to_string());
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(3)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;

        certifier_service
            .create_open_message(&signed_entity_type, &protocol_message)
            .await
            .unwrap();

        let genesis_certificate =
            fixture.create_genesis_certificate(certifier_service.network, beacon.epoch - 1);
        certifier_service
            .certificate_repository
            .create_certificate(genesis_certificate)
            .await
            .unwrap();

        let mut signatures = Vec::new();
        for signer_fixture in fixture.signers_fixture() {
            if let Some(signature) = signer_fixture.sign(&protocol_message) {
                signatures.push(signature);
            }
        }
        for signature in signatures {
            certifier_service
                .register_single_signature(&signed_entity_type, &signature)
                .await
                .expect("register_single_signature should not fail");
        }

        let create_certificate_result = certifier_service
            .create_certificate(&signed_entity_type)
            .await
            .unwrap();
        assert!(create_certificate_result.is_some());

        let certificate_created = create_certificate_result.unwrap();
        certifier_service
            .certificate_verifier
            .verify_certificate(&certificate_created)
            .await
            .unwrap();

        let open_message = certifier_service
            .get_open_message(&signed_entity_type)
            .await
            .unwrap()
            .unwrap();
        assert!(open_message.is_certified);

        let certificate_retrieved = certifier_service
            .get_certificate_by_hash(&certificate_created.hash)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(certificate_created, certificate_retrieved);

        let latest_certificates = certifier_service.get_latest_certificates(10).await.unwrap();
        assert!(!latest_certificates.is_empty());
    }

    mod parent_certificate_selection {
        use super::*;

        struct CreatedCertificate {
            certificate: Certificate,
            #[cfg(feature = "snark")]
            genesis_hash: String,
            concatenation_certificate_hash: String,
        }

        struct PreparedCertification {
            certifier_service: MithrilCertifierService,
            signed_entity_type: SignedEntityType,
            #[cfg(feature = "snark")]
            genesis_hash: String,
            concatenation_certificate_hash: String,
        }

        async fn prepare_certification_after_a_concatenation_certificate(
            snapshot_directory: PathBuf,
            aggregate_signature_type: AggregateSignatureType,
            mithril_era: SupportedEra,
        ) -> PreparedCertification {
            let beacon = CardanoDbBeacon::new(3, 1);
            let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
            let mut protocol_message = ProtocolMessage::new();
            protocol_message
                .set_message_part(ProtocolMessagePartKey::CurrentEpoch, "3".to_string());
            let fixture = MithrilFixtureBuilder::default()
                .with_signers(3)
                .build_at_epoch(beacon.epoch);
            let mut certifier_service =
                setup_certifier_service(snapshot_directory, &fixture, beacon.epoch).await;
            let multi_signature: ProtocolMultiSignature =
                fake_keys::multi_signature()[0].try_into().unwrap();
            let mut mock_multi_signer = MockMultiSigner::new();
            mock_multi_signer
                .expect_aggregate_signature_type()
                .return_const(aggregate_signature_type);
            mock_multi_signer
                .expect_create_multi_signature()
                .return_once(move |_, _| {
                    Ok(Some(MultiSignatureWithAncillaryData {
                        multi_signature,
                        ancillary_prover_data: None,
                        ancillary_verifier_data: None,
                    }))
                });
            certifier_service.multi_signer = Arc::new(mock_multi_signer);
            let mut mock_certificate_verifier = MockCertificateVerifier::new();
            mock_certificate_verifier
                .expect_verify_certificate()
                .returning(|_| Ok(None));
            certifier_service.certificate_verifier = Arc::new(mock_certificate_verifier);
            certifier_service
                .create_open_message(&signed_entity_type, &protocol_message)
                .await
                .unwrap();

            let genesis_certificate = fixture.create_genesis_certificate_for_era(
                certifier_service.network,
                beacon.epoch - 1,
                mithril_era,
            );
            let concatenation_certificate = Certificate {
                hash: "concatenation_certificate".to_string(),
                previous_hash: genesis_certificate.hash.clone(),
                epoch: beacon.epoch,
                ..fake_data::certificate("concatenation_certificate")
            };
            for certificate in [&genesis_certificate, &concatenation_certificate] {
                certifier_service
                    .certificate_repository
                    .create_certificate(certificate.clone())
                    .await
                    .unwrap();
            }

            PreparedCertification {
                certifier_service,
                signed_entity_type,
                #[cfg(feature = "snark")]
                genesis_hash: genesis_certificate.hash,
                concatenation_certificate_hash: concatenation_certificate.hash,
            }
        }

        async fn create_certificate_after_a_concatenation_certificate(
            snapshot_directory: PathBuf,
            aggregate_signature_type: AggregateSignatureType,
            mithril_era: SupportedEra,
        ) -> CreatedCertificate {
            let prepared = prepare_certification_after_a_concatenation_certificate(
                snapshot_directory,
                aggregate_signature_type,
                mithril_era,
            )
            .await;

            let certificate = prepared
                .certifier_service
                .create_certificate(&prepared.signed_entity_type)
                .await
                .unwrap()
                .expect("A certificate should have been created");

            CreatedCertificate {
                certificate,
                #[cfg(feature = "snark")]
                genesis_hash: prepared.genesis_hash,
                concatenation_certificate_hash: prepared.concatenation_certificate_hash,
            }
        }

        #[tokio::test]
        async fn chains_to_the_most_recent_master_certificate_for_concatenation() {
            let created = create_certificate_after_a_concatenation_certificate(
                temp_dir!(),
                AggregateSignatureType::Concatenation,
                SupportedEra::Pythagoras,
            )
            .await;

            assert_eq!(
                created.concatenation_certificate_hash,
                created.certificate.previous_hash
            );
        }

        #[cfg(feature = "snark")]
        #[tokio::test]
        async fn chains_to_the_genesis_certificate_rather_than_a_concatenation_certificate_for_ivc_snark()
         {
            let created = create_certificate_after_a_concatenation_certificate(
                temp_dir!(),
                AggregateSignatureType::IvcSnark,
                SupportedEra::Lagrange,
            )
            .await;

            assert_eq!(created.genesis_hash, created.certificate.previous_hash);
        }

        #[cfg(feature = "snark")]
        #[tokio::test]
        async fn fails_to_find_a_parent_certificate_for_ivc_snark_after_a_legacy_genesis_certificate()
         {
            let prepared = prepare_certification_after_a_concatenation_certificate(
                temp_dir!(),
                AggregateSignatureType::IvcSnark,
                SupportedEra::Pythagoras,
            )
            .await;

            let error = prepared
                .certifier_service
                .create_certificate(&prepared.signed_entity_type)
                .await
                .expect_err("Certificate creation should fail without a compatible parent");

            assert!(
                matches!(
                    error.downcast_ref::<Box<CertifierServiceError>>().map(Box::as_ref),
                    Some(CertifierServiceError::NoParentCertificateFound)
                ),
                "Expected CertifierServiceError::NoParentCertificateFound, got: '{error:?}'"
            );
        }
    }

    #[tokio::test]
    async fn should_not_create_certificate_for_open_message_not_created() {
        let beacon = CardanoDbBeacon::new(1, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(5)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        certifier_service
            .create_certificate(&signed_entity_type)
            .await
            .expect_err("create_certificate should fail");
    }

    #[tokio::test]
    async fn should_not_create_certificate_for_open_message_already_certified() {
        let beacon = CardanoDbBeacon::new(1, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let epoch = beacon.epoch;
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(5)
            .build_at_epoch(beacon.epoch);
        let certifier_service = setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        let mut record = certifier_service
            .open_message_repository
            .create_open_message(epoch, &signed_entity_type, &protocol_message)
            .await
            .unwrap();
        record.is_certified = true;
        certifier_service
            .open_message_repository
            .update_open_message(&record)
            .await
            .unwrap();

        let error = certifier_service
            .create_certificate(&signed_entity_type)
            .await
            .expect_err("create_certificate should fail");

        if let Some(err) = error.downcast_ref::<CertifierServiceError>() {
            assert!(matches!(
                err,
                CertifierServiceError::AlreadyCertified(signed_entity, ..) if signed_entity == &signed_entity_type
            ),);
        } else {
            panic!("Unexpected error {error:?}");
        }
    }

    #[tokio::test]
    async fn should_not_create_certificate_when_no_multi_signature_produced() {
        let mut mock_multi_signer = MockMultiSigner::new();
        mock_multi_signer
            .expect_aggregate_signature_type()
            .return_const(AggregateSignatureType::Concatenation);
        mock_multi_signer
            .expect_create_multi_signature()
            .return_once(move |_, _| Ok(None));
        let beacon = CardanoDbBeacon::new(3, 1);
        let signed_entity_type = SignedEntityType::CardanoDatabase(beacon.clone());
        let protocol_message = ProtocolMessage::new();
        let fixture = MithrilFixtureBuilder::default()
            .with_signers(5)
            .build_at_epoch(beacon.epoch);
        let mut certifier_service =
            setup_certifier_service(temp_dir!(), &fixture, beacon.epoch).await;
        certifier_service.multi_signer = Arc::new(mock_multi_signer);
        certifier_service
            .create_open_message(&signed_entity_type, &protocol_message)
            .await
            .unwrap();

        let genesis_certificate =
            fixture.create_genesis_certificate(certifier_service.network, beacon.epoch - 1);
        certifier_service
            .certificate_repository
            .create_certificate(genesis_certificate)
            .await
            .unwrap();

        let create_certificate_result = certifier_service
            .create_certificate(&signed_entity_type)
            .await
            .unwrap();
        assert!(create_certificate_result.is_none());
    }

    #[tokio::test]
    async fn test_epoch_gap_certificate_chain() {
        let builder = MithrilFixtureBuilder::default();
        let certificate = fake_data::genesis_certificate("whatever");
        let epoch = certificate.epoch + 2;
        let certifier_service =
            setup_certifier_service(temp_dir!(), &builder.build_at_epoch(epoch), epoch).await;
        certifier_service
            .certificate_repository
            .create_certificate(certificate.clone())
            .await
            .unwrap();
        let error = certifier_service.verify_certificate_chain(epoch).await.unwrap_err();

        if let Some(err) = error.downcast_ref::<CertificateEpochGap>() {
            assert_eq!(
                &CertificateEpochGap {
                    certificate_epoch: certificate.epoch,
                    current_epoch: epoch,
                },
                err,
            );
        } else {
            panic!("Unexpected error {error:?}");
        }
    }

    #[tokio::test]
    async fn test_epoch_gap_certificate_chain_ok() {
        let builder = MithrilFixtureBuilder::default();
        let certificate = fake_data::genesis_certificate("whatever");
        let epoch = certificate.epoch + 1;
        let certifier_service =
            setup_certifier_service(temp_dir!(), &builder.build_at_epoch(epoch), epoch).await;
        certifier_service
            .certificate_repository
            .create_certificate(certificate)
            .await
            .unwrap();
        let error = certifier_service.verify_certificate_chain(epoch).await.unwrap_err();

        assert_eq!(
            None,
            error.downcast_ref::<CertificateEpochGap>(),
            "Unexpected error: {error:?}"
        );
    }
}
