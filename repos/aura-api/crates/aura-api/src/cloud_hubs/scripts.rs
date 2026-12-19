//! The commands aura-api runs on a hub's machine over boxd `Exec`, as
//! its login user (who has sudo). Everything about the hub itself (its
//! unit, its checks, where its machine name goes) is run by the
//! hub's own build, `aura hub cloud-setup`, so it is written once, in the
//! harness (`aura-engine-cloud` `hub_host`).
//!
//! # Invariants
//!
//! - No secret is ever on a command line: the machine's name and a
//!   runner's download capability go on stdin. The hub gets no boxd key
//!   (C34).
//! - The hub runs the release CI published: its machine is restored from
//!   that release's snapshot, and the setup job checks the installed
//!   binary is the release's sha256 before it installs the hub's unit; the
//!   sha256 is checked to be plain before it is put in a command
//!   ([`setup_job`]).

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

/// The URL of build `build` on the holder whose node answers at
/// `domain` (`GET /v1/builds/<build>/packed`, as members fetch it).
#[must_use]
pub fn packed_url(domain: &str, build: &str) -> String {
    let base = if domain.starts_with("https://") {
        domain.to_string()
    } else {
        format!("https://{domain}")
    };
    format!("{}/v1/builds/{build}/packed", base.trim_end_matches('/'))
}

/// What a database-pool runner's install is given on stdin: its build's
/// capability as the header curl sends.
#[must_use]
pub fn capability_stdin(capability: &str) -> Vec<u8> {
    format!("Authorization: Bearer {capability}\n").into_bytes()
}

/// The command that starts the setup job, detached in a transient
/// systemd unit so it outlives the `Exec`. The job checks the installed
/// aura is `sha256` (exit 3 when it isn't), installs the hub's unit
/// (`aura hub cloud-setup unit`) and writes its exit status to `status`
/// in [`SETUP_DIR`]. It takes nothing on stdin and downloads nothing.
/// `None` when `sha256` isn't one.
#[must_use]
pub fn setup_job(sha256: &str) -> Option<String> {
    if !is_sha256(sha256) {
        return None;
    }
    let inner = format!(
        "set -u; d={SETUP_DIR}; rm -f $d/status; \
         ( set -e; \
           if echo \"{sha256}  {AURA}\" | sha256sum -c --status 2>/dev/null; then \
             echo \"aura {sha256} is installed\"; \
           else \
             echo \"the installed aura is not sha256 {sha256}\" >&2; exit 3; \
           fi; \
           {AURA} hub cloud-setup unit \
         ) > $d/log 2>&1; echo $? > $d/status"
    );
    Some(format!(
        "if systemctl is-active --quiet {SETUP_UNIT}; then echo running; exit 0; fi; \
         sudo -n install -d -m 0700 {SETUP_DIR} || exit 1; \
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

/// Writes the machine name on stdin to the hub's `machine` file, which
/// its fence check at start reads once it has a boxd key of its own.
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

/// Restarts the hub, so it starts with its grant.
#[must_use]
pub fn restart() -> String {
    "sudo -n systemctl restart aura-hub.service".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    const BUILD: &str = "0123456789abcdef";

    #[test]
    fn the_setup_job_checks_the_restored_release_and_downloads_nothing() {
        let job = setup_job(SHA).expect("plain");
        assert!(job.contains(&format!("{SHA}  /usr/local/bin/aura")));
        assert!(job.find("sha256sum -c") < job.find("hub cloud-setup unit"));
        assert!(job.contains("exit 3"));
        assert!(job.contains("systemd-run"));
        for absent in ["curl", "capability", "cat >", "https://"] {
            assert!(!job.contains(absent), "{absent}");
        }
        for bad in ["abc", "'; id; '", &"A".repeat(64)] {
            assert!(setup_job(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_runners_capability_goes_on_stdin_never_in_its_url() {
        let capability = "c".repeat(64);
        let url = packed_url("aura-builds-x.boxd.sh", BUILD);
        assert_eq!(
            url,
            "https://aura-builds-x.boxd.sh/v1/builds/0123456789abcdef/packed"
        );
        assert!(!url.contains(&capability));
        let stdin = String::from_utf8(capability_stdin(&capability)).expect("utf8");
        assert_eq!(stdin, format!("Authorization: Bearer {capability}\n"));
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
