//! The commands aura-api runs on a hub's machine over boxd `Exec`, as
//! its login user (who has sudo). Everything about the hub itself (its
//! unit, its checks, where its key and machine name go) is run by the
//! hub's own build, `aura hub cloud-setup`, so it is written once, in the
//! harness (`aura-engine-cloud` `hub_host`).
//!
//! # Invariants
//!
//! - No secret is ever on a command line: the hub's key and its machine's
//!   name go on stdin.
//! - The build is the one aura-api's config names, checked by sha256
//!   before it is installed; both are checked to be plain before they
//!   are put in a command ([`setup_job`]).

use crate::config::is_sha256;

/// The installed aura on the hub's machine.
const AURA: &str = "/usr/local/bin/aura";
/// The hub's system user and its home.
const HUB_USER: &str = "aura-hub";
const HUB_HOME: &str = "/var/lib/aura-hub";
/// Where the setup job keeps its exit status and log.
const SETUP_DIR: &str = "/var/lib/aura-hub-setup";
/// The setup job's transient unit.
const SETUP_UNIT: &str = "aura-hub-setup";

/// `aura <args>` as the hub's user, with its own home and nothing else in
/// its environment, from `/` (so no folder's `.env` is read).
fn as_hub_user(args: &str) -> String {
    format!("cd / && sudo -n -u {HUB_USER} env -i HOME={HUB_HOME} LANG=C.UTF-8 {AURA} {args}")
}

/// Whether `url` may go into a command: https, and none of the
/// characters a shell treats specially.
fn plain_url(url: &str) -> bool {
    url.starts_with("https://")
        && url.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b':' | b'/' | b'.' | b'-' | b'_' | b'~' | b'%')
        })
}

/// The command that starts the setup job, detached in a transient
/// systemd unit so it outlives the `Exec`: download the build at `url`,
/// check it is `sha256`, check it starts, install it, then install the
/// hub's unit with it (`aura hub cloud-setup unit`). It writes its exit
/// status to `status` in [`SETUP_DIR`]. `None` when `url` or `sha256`
/// isn't plain.
#[must_use]
pub fn setup_job(url: &str, sha256: &str) -> Option<String> {
    if !plain_url(url) || !is_sha256(sha256) {
        return None;
    }
    let inner = format!(
        "set -u; d={SETUP_DIR}; mkdir -p $d; rm -f $d/status; \
         ( set -e; t=$(mktemp /var/tmp/aura.XXXXXX); \
           curl -fsSL --retry 3 --connect-timeout 10 --max-time 900 -o \"$t\" \"{url}\"; \
           echo \"{sha256}  $t\" | sha256sum -c --status \
             || {{ echo \"the build is not sha256 {sha256}\" >&2; exit 3; }}; \
           chmod 0755 \"$t\"; \"$t\" --help >/dev/null; \
           install -m 0755 \"$t\" {AURA}; rm -f \"$t\"; \
           {AURA} hub cloud-setup unit \
         ) > $d/log 2>&1; echo $? > $d/status"
    );
    Some(format!(
        "if systemctl is-active --quiet {SETUP_UNIT}; then echo running; exit 0; fi; \
         sudo -n systemctl reset-failed {SETUP_UNIT} >/dev/null 2>&1; \
         sudo -n systemd-run --quiet --collect --unit={SETUP_UNIT} /bin/sh -c '{inner}' \
         && echo started"
    ))
}

/// The command that says how the setup job stands, one of `status=<n>`
/// (followed by the end of its log), `running` or `lost`. Read it with
/// [`JobStatus::parse`].
#[must_use]
pub fn setup_status() -> String {
    format!(
        "d={SETUP_DIR}; if sudo -n test -f $d/status; then \
           echo \"status=$(sudo -n cat $d/status)\"; sudo -n tail -c 600 $d/log; \
         elif systemctl is-active --quiet {SETUP_UNIT}; then echo running; \
         else echo lost; fi"
    )
}

/// How the setup job stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobStatus {
    /// Still running.
    Running,
    /// It ended, 0 for success, with the end of its log.
    Ended { code: i32, log: String },
    /// Neither running nor ended: the machine restarted under it.
    Lost,
}

impl JobStatus {
    /// Reads [`setup_status`]'s output.
    #[must_use]
    pub fn parse(out: &str) -> Self {
        let mut lines = out.lines();
        let first = lines.next().unwrap_or_default().trim();
        if first == "running" {
            return Self::Running;
        }
        match first.strip_prefix("status=") {
            Some(code) => Self::Ended {
                code: code.trim().parse().unwrap_or(-1),
                log: lines.collect::<Vec<_>>().join("\n").trim().to_string(),
            },
            None => Self::Lost,
        }
    }
}

/// The hub's own checks; exits 0 printing `ok`, else 1 with the reason.
#[must_use]
pub fn checks() -> String {
    format!("{AURA} hub cloud-setup check")
}

/// Writes the key on stdin to the hub's `boxd.key`, `0600`, owned by
/// [`HUB_USER`].
#[must_use]
pub fn key_file() -> String {
    format!("{AURA} hub cloud-setup key-file")
}

/// Writes the machine name on stdin to the hub's `machine` file, which
/// its fence check at start reads.
#[must_use]
pub fn machine_file() -> String {
    format!("{AURA} hub cloud-setup machine-file")
}

/// Makes the hub's own Ed25519 key if it has none and prints its public
/// half.
#[must_use]
pub fn hub_key() -> String {
    as_hub_user("hub key")
}

/// Has the hub keep its grant; `None` when a value isn't plain.
#[must_use]
pub fn hub_granted(hub_id: &str, user: &str, api: &str) -> Option<String> {
    let plain = |v: &str| {
        !v.is_empty()
            && v.len() <= 253
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b':' | b'/'))
    };
    (plain(hub_id) && plain(user) && plain(api)).then(|| {
        as_hub_user(&format!(
            "hub granted --hub-id '{hub_id}' --user '{user}' --api '{api}'"
        ))
    })
}

/// Restarts the hub, so it starts with its key and grant.
#[must_use]
pub fn restart() -> String {
    "sudo -n systemctl restart aura-hub.service".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn the_setup_job_takes_only_plain_urls_and_real_sha256s() {
        let url = "https://github.com/o/r/releases/download/hub-build/aura";
        let job = setup_job(url, SHA).expect("plain");
        assert!(job.contains(url) && job.contains(SHA));
        assert!(job.contains("hub cloud-setup unit"));
        assert!(job.contains("systemd-run"));
        for bad in [
            "http://x/aura",
            "https://x/a'b",
            "https://x/$(id)",
            "https://x/a b",
            "https://x/a;b",
        ] {
            assert!(setup_job(bad, SHA).is_none(), "{bad}");
        }
        assert!(setup_job(url, "abc").is_none());
    }

    #[test]
    fn the_job_status_reads_each_answer() {
        assert_eq!(JobStatus::parse("running\n"), JobStatus::Running);
        assert_eq!(JobStatus::parse("lost\n"), JobStatus::Lost);
        assert_eq!(JobStatus::parse(""), JobStatus::Lost);
        assert_eq!(
            JobStatus::parse("status=0\nok\n"),
            JobStatus::Ended {
                code: 0,
                log: "ok".to_string()
            }
        );
        assert_eq!(
            JobStatus::parse("status=3\nthe build is not sha256 x"),
            JobStatus::Ended {
                code: 3,
                log: "the build is not sha256 x".to_string()
            }
        );
    }

    #[test]
    fn granted_refuses_values_that_arent_plain() {
        assert!(hub_granted("id", "user", "https://api.aura.ai").is_some());
        assert!(hub_granted("id'; rm", "user", "https://api.aura.ai").is_none());
        assert!(hub_granted("", "user", "https://api.aura.ai").is_none());
        let granted = hub_granted("id", "u", "https://api.aura.ai").expect("plain");
        assert!(granted.contains("sudo -n -u aura-hub env -i"));
    }
}
