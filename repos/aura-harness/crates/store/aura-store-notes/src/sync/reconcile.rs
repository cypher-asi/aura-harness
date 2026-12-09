//! The pure three-way decision for one path, as textcat's
//! `reconcile::decide`: what this device has, what both sides had when
//! they last synced, and what the cloud has, each as a content hash
//! (`None` when there is no file).

/// What to do with one path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Both sides agree; remember that they do
    Agree,
    /// Send this device's file
    Upload,
    /// Take the cloud's file
    Download,
    /// Delete the cloud's file: it was deleted here
    DeleteRemote,
    /// The cloud deleted it: move this device's file to the trash
    TrashLocal,
    /// Both changed it differently: keep this device's file, save the
    /// cloud's as a conflict copy beside it
    Conflict,
}

/// What to do with a path whose file hashes to `local` here, `base` at
/// the last sync and `remote` in the cloud. A deletion loses to a change
/// made on the other side, so nothing edited is ever lost.
#[must_use]
pub fn decide(local: Option<&str>, base: Option<&str>, remote: Option<&str>) -> Action {
    if local == remote {
        return Action::Agree;
    }
    match (local == base, remote == base) {
        // Only the cloud changed.
        (true, _) if remote.is_none() => Action::TrashLocal,
        (true, _) => Action::Download,
        // Only this device changed.
        (false, true) if local.is_none() => Action::DeleteRemote,
        (false, true) => Action::Upload,
        // Both changed, differently.
        (false, false) => match (local, remote) {
            (None, _) => Action::Download,
            (_, None) => Action::Upload,
            _ => Action::Conflict,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::{Agree, Conflict, DeleteRemote, Download, TrashLocal, Upload};

    #[test]
    fn every_three_way_case_is_decided() {
        let (a, b, c) = (Some("a"), Some("b"), Some("c"));
        for (local, base, remote, action) in [
            (a, a, a, Agree),
            (None, None, None, Agree),
            (b, a, b, Agree),
            (None, a, None, Agree),
            (a, a, b, Download),
            (None, None, a, Download),
            (a, a, None, TrashLocal),
            (b, a, a, Upload),
            (a, None, None, Upload),
            (None, a, a, DeleteRemote),
            (b, a, c, Conflict),
            (b, None, c, Conflict),
            (None, a, b, Download),
            (b, a, None, Upload),
        ] {
            assert_eq!(
                decide(local, base, remote),
                action,
                "{local:?} {base:?} {remote:?}"
            );
        }
    }
}
