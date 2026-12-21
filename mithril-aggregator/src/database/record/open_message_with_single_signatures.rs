use chrono::{DateTime, Utc};
use sqlite::Row;
use uuid::Uuid;

use mithril_common::entities::{
    Epoch, PartyId, ProtocolMessage, SignedEntityType, SingleSignature,
};
use mithril_persistence::sqlite::{HydrationError, Projection, SqLiteEntity};

use crate::database::record::OpenMessageRecord;

/// Open Message with associated single signatures if any.
#[derive(Debug, Clone)]
pub struct OpenMessageWithSingleSignaturesRecord {
    /// OpenMessage unique identifier
    pub open_message_id: Uuid,

    /// Epoch
    pub epoch: Epoch,

    /// Type of message
    pub signed_entity_type: SignedEntityType,

    /// Message used by the Mithril Protocol
    pub protocol_message: ProtocolMessage,

    /// Has this message been converted into a Certificate?
    pub is_certified: bool,

    /// Has this open message expired
    pub is_expired: bool,

    /// associated single signatures
    pub single_signatures: Vec<SingleSignature>,

    /// Message creation datetime, it is set by the database.
    pub created_at: DateTime<Utc>,

    /// Message expiration datetime, if it exists.
    pub expires_at: Option<DateTime<Utc>>,
}

impl OpenMessageWithSingleSignaturesRecord {
    /// Check if a single signature of the given party is associated with the open message
    pub fn contains_signature_from(&self, party_id: &PartyId) -> bool {
        self.single_signatures
            .iter()
            .any(|single_signature| &single_signature.party_id == party_id)
    }
}

impl From<OpenMessageWithSingleSignaturesRecord> for OpenMessageRecord {
    fn from(value: OpenMessageWithSingleSignaturesRecord) -> Self {
        Self {
            open_message_id: value.open_message_id,
            epoch: value.epoch,
            signed_entity_type: value.signed_entity_type,
            protocol_message: value.protocol_message,
            is_certified: value.is_certified,
            is_expired: value.is_expired,
            created_at: value.created_at,
            expires_at: value.expires_at,
        }
    }
}

impl SqLiteEntity for OpenMessageWithSingleSignaturesRecord {
    fn hydrate(row: Row) -> Result<Self, HydrationError>
    where
        Self: Sized,
    {
        let single_signatures = &row.read::<&str, _>(9);
        let single_signatures: Vec<SingleSignature> = serde_json::from_str(single_signatures)
            .map_err(|e| {
                HydrationError::InvalidData(format!(
                    "Could not parse single signatures JSON: '{single_signatures}'. Error: {e}"
                ))
            })?;

        let open_message = OpenMessageRecord::hydrate(row)?;

        let open_message = Self {
            open_message_id: open_message.open_message_id,
            epoch: open_message.epoch,
            signed_entity_type: open_message.signed_entity_type,
            protocol_message: open_message.protocol_message,
            is_certified: open_message.is_certified,
            is_expired: open_message.is_expired,
            single_signatures,
            created_at: open_message.created_at,
            expires_at: open_message.expires_at,
        };

        Ok(open_message)
    }

    fn get_projection() -> Projection {
        Projection::from(&[
            (
                "open_message_id",
                "{:open_message:}.open_message_id",
                "text",
            ),
            (
                "epoch_setting_id",
                "{:open_message:}.epoch_setting_id",
                "int",
            ),
            ("beacon", "{:open_message:}.beacon", "text"),
            (
                "signed_entity_type_id",
                "{:open_message:}.signed_entity_type_id",
                "int",
            ),
            (
                "protocol_message",
                "{:open_message:}.protocol_message",
                "text",
            ),
            ("is_certified", "{:open_message:}.is_certified", "bool"),
            ("is_expired", "{:open_message:}.is_expired", "bool"),
            ("created_at", "{:open_message:}.created_at", "text"),
            ("expires_at", "{:open_message:}.expires_at", "text"),
            (
                "single_signatures",
                "case when {:single_signature:}.signer_id is null then json('[]') \
else json_group_array( \
    json_object( \
        'party_id', {:single_signature:}.signer_id, \
        'signature', {:single_signature:}.signature, \
        'indexes', json({:single_signature:}.lottery_indexes) \
    ) \
) end",
                "text",
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use mithril_common::test::double::{Dummy, fake_data};

    use super::*;

    fn open_message_with_signatures_from(
        party_ids: &[&str],
    ) -> OpenMessageWithSingleSignaturesRecord {
        OpenMessageWithSingleSignaturesRecord {
            open_message_id: Uuid::new_v4(),
            epoch: Epoch(1),
            signed_entity_type: SignedEntityType::dummy(),
            protocol_message: ProtocolMessage::default(),
            is_certified: false,
            is_expired: false,
            single_signatures: party_ids
                .iter()
                .map(|party_id| SingleSignature {
                    party_id: party_id.to_string(),
                    ..fake_data::single_signature(vec![1, 4, 5])
                })
                .collect(),
            created_at: Utc::now(),
            expires_at: None,
        }
    }

    #[test]
    fn contains_signature_from_a_party_with_a_single_signature() {
        let open_message = open_message_with_signatures_from(&["party-1", "party-2"]);

        assert!(open_message.contains_signature_from(&"party-2".to_string()));
    }

    #[test]
    fn does_not_contain_signature_from_a_party_without_single_signature() {
        let open_message = open_message_with_signatures_from(&["party-1", "party-2"]);

        assert!(!open_message.contains_signature_from(&"party-3".to_string()));
    }
}
