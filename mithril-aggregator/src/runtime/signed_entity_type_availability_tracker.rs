use std::sync::Mutex;

use chrono::{DateTime, Utc};

use mithril_common::entities::SignedEntityType;

/// Keeps the time at which the aggregator first saw each signed entity type available on chain,
/// which is about the time at which the signers can start to sign it.
///
/// Only the signed entity types available at the last record are kept, so the tracker holds at
/// most one entry per enabled signed entity type.
#[derive(Debug, Default)]
pub struct SignedEntityTypeAvailabilityTracker {
    first_seen: Mutex<Vec<(SignedEntityType, DateTime<Utc>)>>,
}

impl SignedEntityTypeAvailabilityTracker {
    /// Create a new empty tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the signed entity types available at `now`.
    ///
    /// The types not seen before are recorded with `now`, the types already seen keep their first
    /// time, and the types that are no longer available are dropped.
    pub fn record_available(&self, available: Vec<SignedEntityType>, now: DateTime<Utc>) {
        let mut first_seen = self.first_seen.lock().unwrap();
        let previously_seen = std::mem::take(&mut *first_seen);

        *first_seen = available
            .into_iter()
            .map(|signed_entity_type| {
                let seen_at = previously_seen
                    .iter()
                    .find(|(seen_type, _)| seen_type == &signed_entity_type)
                    .map(|(_, seen_at)| *seen_at)
                    .unwrap_or(now);
                (signed_entity_type, seen_at)
            })
            .collect();
    }

    /// Get the time at which the given signed entity type was first seen available, if it is
    /// still available at the last record.
    pub fn first_seen_at(&self, signed_entity_type: &SignedEntityType) -> Option<DateTime<Utc>> {
        self.first_seen
            .lock()
            .unwrap()
            .iter()
            .find(|(seen_type, _)| seen_type == signed_entity_type)
            .map(|(_, seen_at)| *seen_at)
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use mithril_common::entities::{BlockNumber, Epoch};

    use super::*;

    fn mithril_stake_distribution() -> SignedEntityType {
        SignedEntityType::MithrilStakeDistribution(Epoch(5))
    }

    fn cardano_transactions(block_number: u64) -> SignedEntityType {
        SignedEntityType::CardanoTransactions(Epoch(5), BlockNumber(block_number))
    }

    #[test]
    fn a_signed_entity_type_never_recorded_has_no_first_seen_time() {
        let tracker = SignedEntityTypeAvailabilityTracker::new();

        assert_eq!(None, tracker.first_seen_at(&mithril_stake_distribution()));
    }

    #[test]
    fn record_new_available_signed_entity_types_with_the_given_time() {
        let tracker = SignedEntityTypeAvailabilityTracker::new();
        let now = Utc::now();

        tracker.record_available(
            vec![mithril_stake_distribution(), cardano_transactions(100)],
            now,
        );

        assert_eq!(
            Some(now),
            tracker.first_seen_at(&mithril_stake_distribution())
        );
        assert_eq!(Some(now), tracker.first_seen_at(&cardano_transactions(100)));
    }

    #[test]
    fn keep_the_first_time_of_a_signed_entity_type_still_available() {
        let tracker = SignedEntityTypeAvailabilityTracker::new();
        let first_time = Utc::now();
        let later_time = first_time + TimeDelta::seconds(60);

        tracker.record_available(vec![mithril_stake_distribution()], first_time);
        tracker.record_available(
            vec![mithril_stake_distribution(), cardano_transactions(100)],
            later_time,
        );

        assert_eq!(
            Some(first_time),
            tracker.first_seen_at(&mithril_stake_distribution())
        );
        assert_eq!(
            Some(later_time),
            tracker.first_seen_at(&cardano_transactions(100))
        );
    }

    #[test]
    fn drop_the_signed_entity_types_no_longer_available() {
        let tracker = SignedEntityTypeAvailabilityTracker::new();
        let first_time = Utc::now();
        let later_time = first_time + TimeDelta::seconds(60);

        tracker.record_available(
            vec![mithril_stake_distribution(), cardano_transactions(100)],
            first_time,
        );
        tracker.record_available(
            vec![mithril_stake_distribution(), cardano_transactions(115)],
            later_time,
        );

        assert_eq!(None, tracker.first_seen_at(&cardano_transactions(100)));
        assert_eq!(
            Some(later_time),
            tracker.first_seen_at(&cardano_transactions(115))
        );
    }

    #[test]
    fn a_signed_entity_type_available_again_after_being_dropped_gets_a_new_time() {
        let tracker = SignedEntityTypeAvailabilityTracker::new();
        let first_time = Utc::now();
        let second_time = first_time + TimeDelta::seconds(60);
        let third_time = second_time + TimeDelta::seconds(60);

        tracker.record_available(vec![mithril_stake_distribution()], first_time);
        tracker.record_available(vec![], second_time);
        tracker.record_available(vec![mithril_stake_distribution()], third_time);

        assert_eq!(
            Some(third_time),
            tracker.first_seen_at(&mithril_stake_distribution())
        );
    }
}
