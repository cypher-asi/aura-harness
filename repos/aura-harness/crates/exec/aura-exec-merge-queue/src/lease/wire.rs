//! Git skips the CAS for an up-to-date ref. Even two pushes with a
//! frozen clock and identical records must propose distinct commits.
//! Old coordinators subtract ten minutes from `expires_at` to decide
//! whether a lease can be released manually. Keep that view for them;
//! upgraded readers use the shorter grant only when explicitly written.
use super::{DateTime, Duration, LeaseRecord, LeaseTimes, QueueError, Utc};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Message {
    #[serde(flatten)]
    record: LeaseRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    grant_until: Option<DateTime<Utc>>,
    nonce: Option<uuid::Uuid>,
}

pub(super) fn encode(record: &LeaseRecord, times: LeaseTimes) -> Result<String, QueueError> {
    let mut message = Message {
        record: record.clone(),
        grant_until: None,
        nonce: Some(uuid::Uuid::new_v4()),
    };
    // A release must be immediately visible even to old readers.
    if times == LeaseTimes::default() && record.expires_at != DateTime::<Utc>::UNIX_EPOCH {
        message.grant_until = Some(record.expires_at);
        message.record.expires_at += Duration::minutes(10) - times.ttl;
    }
    serde_json::to_string(&message)
        .map_err(|e| QueueError::Corrupt(format!("encoding the lease: {e}")))
}

pub(super) fn decode(message: &str) -> serde_json::Result<(LeaseRecord, bool)> {
    let Message {
        mut record,
        grant_until,
        nonce,
    } = serde_json::from_str(message)?;
    if let Some(end) = grant_until {
        record.expires_at = end.min(record.expires_at);
    }
    Ok((record, nonce.is_some()))
}
