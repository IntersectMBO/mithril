use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
use crate::common::test::Dummy;

use crate::feedback::{FeedbackSender, MithrilEvent, MithrilEventCardanoDatabase};

/// A circuit breaker for a download location, meant to be shared across every location backed by
/// the same downloader kind within one batch (e.g., one per download_unpack() call for all Ipfs locations).
#[derive(Clone)]
pub struct CircuitBreaker {
    triggered: Arc<AtomicBool>,
    feedback_sender: FeedbackSender,
    download_id: String,
    source: String,
}

impl CircuitBreaker {
    /// Create a circuit breaker for the given download `source` (e.g. `IPFS`), named in the event
    /// reported when it trips.
    #[cfg(any(test, feature = "unstable"))]
    pub fn new(feedback_sender: FeedbackSender, download_id: &str, source: &str) -> Self {
        Self {
            triggered: Arc::new(AtomicBool::new(false)),
            feedback_sender,
            download_id: download_id.to_string(),
            source: source.to_string(),
        }
    }

    #[cfg(test)]
    pub fn new_triggered() -> Self {
        Self {
            triggered: Arc::new(AtomicBool::new(true)),
            ..Self::dummy()
        }
    }

    /// Trigger the circuit breaker, reporting it through a feedback event the first time only.
    pub async fn trigger(&self) {
        let was_triggered = self.triggered.swap(true, Ordering::Relaxed);
        if !was_triggered {
            self.feedback_sender
                .send_event(MithrilEvent::CardanoDatabase(
                    MithrilEventCardanoDatabase::DownloadSourceDisabled {
                        download_id: self.download_id.clone(),
                        source: self.source.clone(),
                    },
                ))
                .await;
        }
    }

    pub fn is_triggered(&self) -> bool {
        self.triggered.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
impl Dummy for CircuitBreaker {
    fn dummy() -> Self {
        Self::new(FeedbackSender::new(&[]), "download_id", "source")
    }
}

#[cfg(test)]
mod tests {
    use crate::feedback::{
        FeedbackReceiver, FeedbackSender, MithrilEvent, MithrilEventCardanoDatabase,
        StackFeedbackReceiver,
    };

    use super::*;

    #[tokio::test]
    async fn trigger_sends_a_download_source_disabled_event_only_once() {
        let feedback_receiver = Arc::new(StackFeedbackReceiver::new());
        let circuit_breaker = CircuitBreaker::new(
            FeedbackSender::new(&[feedback_receiver.clone() as Arc<dyn FeedbackReceiver>]),
            "download_id",
            "source",
        );

        circuit_breaker.trigger().await;
        circuit_breaker.trigger().await;

        assert!(circuit_breaker.is_triggered());
        assert_eq!(
            vec![MithrilEvent::CardanoDatabase(
                MithrilEventCardanoDatabase::DownloadSourceDisabled {
                    download_id: "download_id".to_string(),
                    source: "source".to_string(),
                }
            )],
            feedback_receiver.stacked_events()
        );
    }
}
