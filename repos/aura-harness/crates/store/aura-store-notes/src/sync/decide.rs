//! The decision for one path, as textcat makes it: what this device has,
//! the last state both sides agreed on (the [`super::Base`]) and what the
//! cloud has. This device changed the path when its hash differs from
//! the base's; the cloud did when its version differs from the base's.

/// The cloud's side of a path: its version and hash (`None` for a
/// tombstone). No row at all is `None` in [`decide`].
pub type RemoteSide<'a> = (u32, Option<&'a str>);

/// What to do with one path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Nothing changed (a new mtime is recorded)
    Keep,
    /// Both sides hold the same thing now: take the cloud's version
    Adopt,
    /// Send this device's file, naming `base_version`
    Upload {
        /// The version the commit names
        base_version: u32,
    },
    /// Delete the path in the cloud: it was deleted here
    DeleteRemote {
        /// The version the commit names
        base_version: u32,
    },
    /// Take the cloud's file
    Download,
    /// The cloud holds a tombstone: move this device's file to the trash
    TrashLocal,
    /// Both changed it differently: keep this device's file, write the
    /// cloud's beside it, and send this device's over the cloud's version
    Conflict,
}

/// What to do with a path whose last agreed state is `base` (version
/// and hash), which hashes to `local` here and is `remote` in the cloud
/// (`None` with no row). An edit always beats a delete.
#[must_use]
pub fn decide(
    base: Option<RemoteSide<'_>>,
    local: Option<&str>,
    remote: Option<RemoteSide<'_>>,
) -> Action {
    // A base the cloud no longer has a row for is forgotten: the path is
    // new again (upload over 0, delete nothing).
    let base = base.filter(|(version, _)| remote.is_some() || *version == 0);
    let (base_version, base_hash) = base.unwrap_or((0, None));
    let (remote_version, remote_hash) = remote.unwrap_or((0, None));
    let local_changed = local != base_hash;
    let remote_changed = remote_version != base_version;
    match (local_changed, remote_changed) {
        (false, false) => Action::Keep,
        (true, false) if local.is_some() => Action::Upload { base_version },
        (true, false) => Action::DeleteRemote { base_version },
        (false, true) if remote_hash == local => Action::Adopt,
        (false, true) if remote_hash.is_none() => Action::TrashLocal,
        (false, true) => Action::Download,
        (true, true) if local == remote_hash => Action::Adopt,
        (true, true) if local.is_none() => Action::Download,
        (true, true) if remote_hash.is_none() => Action::Upload {
            base_version: remote_version,
        },
        (true, true) => Action::Conflict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::{Adopt, Conflict, DeleteRemote, Download, Keep, TrashLocal, Upload};

    #[test]
    fn every_case_of_textcats_table_is_decided() {
        let (a, b, c) = (Some("a"), Some("b"), Some("c"));
        let up = |base_version| Upload { base_version };
        for (base, local, remote, action) in [
            (Some((2, a)), a, Some((2, a)), Keep),
            (None, None, None, Keep),
            (Some((2, a)), b, Some((2, a)), up(2)),
            (
                Some((2, a)),
                None,
                Some((2, a)),
                DeleteRemote { base_version: 2 },
            ),
            (None, a, None, up(0)),
            (Some((2, a)), a, Some((3, b)), Download),
            (Some((2, a)), a, Some((3, None)), TrashLocal),
            (Some((2, a)), b, Some((3, b)), Adopt),
            (Some((2, a)), None, Some((3, None)), Adopt),
            (Some((2, a)), None, Some((3, b)), Download),
            (Some((2, a)), b, Some((3, None)), up(3)),
            (Some((2, a)), b, Some((3, c)), Conflict),
            (None, a, Some((4, b)), Conflict),
            (None, a, Some((4, None)), up(4)),
            // No row, but a base: the path is new again.
            (Some((2, a)), a, None, up(0)),
            (Some((2, a)), None, None, Keep),
        ] {
            assert_eq!(
                decide(base, local, remote),
                action,
                "{base:?} {local:?} {remote:?}"
            );
        }
    }
}
