//! When the next pass runs, by textcat's policy: no request is retried
//! on its own, the whole pass reruns, and every pass is idempotent.
//!
//! | After | Next pass |
//! |---|---|
//! | a clean pass | the poll interval (5 s in front, 60 s behind) |
//! | a save | [`AFTER_SAVE`] |
//! | 401 | none until the user signs in again |
//! | 404 on a library route | none for that root: its library is gone |
//! | 502/503/504, no connection, a timeout | max([`OFFLINE_FLOOR`], the poll interval) |
//! | 400, 409, 413, 500, any other status | the poll interval, the error shown |
//! | a conflict, a missing object, a failed transfer | [`RERUN_SOON`] |

use super::{poll_interval, CloudError, PassReport};
use std::time::Duration;

/// How soon a pass reruns when the cloud moved under it.
pub const RERUN_SOON: Duration = Duration::from_millis(250);
/// The shortest wait while the cloud is unreachable.
pub const OFFLINE_FLOOR: Duration = Duration::from_secs(30);
/// How soon a pass runs after a save.
pub const AFTER_SAVE: Duration = Duration::from_secs(2);

/// What to do after a pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Run the next pass after this long.
    In(Duration),
    /// Signed out: sync stops until the user signs in again.
    UntilSignedIn,
    /// The root's library is gone: the root stops syncing.
    StopRoot,
}

/// When the pass after one that ended in `result` runs, with Notes in
/// front when `focused`.
#[must_use]
pub fn next_pass(result: &Result<PassReport, CloudError>, focused: bool) -> Next {
    let poll = poll_interval(focused);
    match result {
        Ok(report) if report.rerun_soon() => Next::In(RERUN_SOON),
        Ok(_) => Next::In(poll),
        Err(CloudError::SignedOut) => Next::UntilSignedIn,
        Err(CloudError::LibraryGone(_)) => Next::StopRoot,
        Err(CloudError::Offline(_)) => Next::In(poll.max(OFFLINE_FLOOR)),
        Err(error) if error.reruns_soon() => Next::In(RERUN_SOON),
        Err(_) => Next::In(poll),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::api::ErrorCode;
    use crate::sync::Failure;
    use aura_core_notes::NotePath;

    fn after(error: CloudError, focused: bool) -> Next {
        next_pass(&Err(error), focused)
    }

    #[test]
    fn each_failure_class_gets_textcats_delay() {
        let secs = |s| Next::In(Duration::from_secs(s));
        let path = NotePath::new("a.md").unwrap();
        let refused = CloudError::Refused {
            status: 413,
            code: ErrorCode::QuotaExceeded,
            message: String::new(),
        };
        for (error, focused, next) in [
            (CloudError::SignedOut, true, Next::UntilSignedIn),
            (CloudError::LibraryGone("l".into()), true, Next::StopRoot),
            (CloudError::Offline("down".into()), true, secs(30)),
            (CloudError::Offline("down".into()), false, secs(60)),
            (refused.clone(), true, secs(5)),
            (refused, false, secs(60)),
            (CloudError::Changed(path), true, Next::In(RERUN_SOON)),
            (
                CloudError::MissingObject("h".into()),
                false,
                Next::In(RERUN_SOON),
            ),
            (
                CloudError::Transfer("short".into()),
                true,
                Next::In(RERUN_SOON),
            ),
        ] {
            assert_eq!(after(error.clone(), focused), next, "{error:?} {focused}");
        }
    }

    #[test]
    fn a_pass_reruns_soon_only_when_the_cloud_moved_under_it() {
        let path = NotePath::new("a.md").unwrap();
        let clean = PassReport::default();
        assert_eq!(
            next_pass(&Ok(clean.clone()), true),
            Next::In(Duration::from_secs(5))
        );
        let mut moved = clean.clone();
        moved.failed.push((
            path.clone(),
            Failure::Cloud(CloudError::Changed(path.clone())),
        ));
        assert_eq!(next_pass(&Ok(moved), false), Next::In(RERUN_SOON));
        let mut local = clean;
        local
            .failed
            .push((path, Failure::Local("unreadable".into())));
        assert_eq!(
            next_pass(&Ok(local), false),
            Next::In(Duration::from_secs(60))
        );
    }
}
