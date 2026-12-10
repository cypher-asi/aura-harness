//! The watchdog's loop on a fake runner and a recording systemd: a
//! stalled renewal stops the runner and ends the node for a restart, a
//! healthy one (slow renewals included) is pinged and never restarted.
//! And the notify socket, as systemd names it.

use super::*;
use aura_engine_cloud::sd_notify::{Notifier, Notify};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::Instant;

/// What the node told systemd.
#[derive(Default)]
struct Recorder(parking_lot::Mutex<Vec<String>>);

impl Notify for Recorder {
    fn notify(&self, state: &str) {
        self.0.lock().push(state.to_string());
    }
}

impl Recorder {
    fn sent(&self) -> Vec<String> {
        self.0.lock().clone()
    }

    fn pings(&self) -> usize {
        self.sent().iter().filter(|s| *s == "WATCHDOG=1").count()
    }
}

/// A runner whose lease call under way has waited as `waited` says at
/// the time since it started; its stop hangs when `stop_hangs`.
struct Fake {
    started: Instant,
    waited: fn(Duration) -> Option<Duration>,
    stop_hangs: bool,
    stopped: AtomicBool,
}

impl Fake {
    fn new(waited: fn(Duration) -> Option<Duration>) -> Self {
        Self {
            started: Instant::now(),
            waited,
            stop_hangs: false,
            stopped: AtomicBool::new(false),
        }
    }
}

impl Watched for Fake {
    fn renewal_waited(&self) -> Option<Duration> {
        (self.waited)(self.started.elapsed())
    }

    async fn stop_runner(&self) {
        if self.stop_hangs {
            std::future::pending::<()>().await;
        }
        self.stopped.store(true, Ordering::SeqCst);
    }
}

/// Renews fine for a minute, then one renewal never returns (q824's
/// push holding the lease's lock).
fn stuck_after_a_minute(elapsed: Duration) -> Option<Duration> {
    elapsed
        .checked_sub(Duration::from_secs(60))
        .or(Some(Duration::ZERO))
}

#[tokio::test(start_paused = true)]
async fn a_stalled_renewal_stops_the_runner_and_restarts_the_node() {
    let fake = Fake::new(stuck_after_a_minute);
    let systemd = Recorder::default();

    let status = restart_when_stalled(&fake, &systemd, PING_EVERY).await;

    assert_eq!(status, STALL_EXIT, "a failure, so systemd starts it again");
    assert!(
        fake.stopped.load(Ordering::SeqCst),
        "the runner was stopped"
    );
    let after = fake.started.elapsed();
    assert!(
        after >= Duration::from_secs(60) + RESTART_AFTER && after < Duration::from_secs(8 * 60),
        "restarted {after:?} in, inside the lease's 10 min"
    );
    let sent = systemd.sent();
    assert_eq!(sent[0], format!("WATCHDOG_USEC={WATCHDOG_USEC}"));
    assert!(systemd.pings() >= 18, "pinged while healthy: {sent:?}");
    let last = sent.last().expect("a status");
    assert!(last.starts_with("STATUS=Restarting"), "{sent:?}");
    assert_eq!(sent[sent.len() - 2], "WATCHDOG=1", "no ping once stalled");
}

/// Renewals that take up to 5 1/2 minutes each (slower than any git call
/// may be) and then return, with the slot taken now and then.
fn slow_but_moving(elapsed: Duration) -> Option<Duration> {
    let secs = elapsed.as_secs();
    if secs % 600 < 20 {
        return None;
    }
    Some(Duration::from_secs(secs % 330))
}

#[tokio::test(start_paused = true)]
async fn a_healthy_renewal_is_pinged_and_never_restarted() {
    for waited in [slow_but_moving as fn(Duration) -> Option<Duration>, |_| {
        None
    }] {
        let fake = Fake::new(waited);
        let systemd = Recorder::default();

        let watching = restart_when_stalled(&fake, &systemd, PING_EVERY);
        let ran = tokio::time::timeout(Duration::from_secs(30 * 60), watching).await;

        assert!(ran.is_err(), "no restart in 30 min");
        assert!(!fake.stopped.load(Ordering::SeqCst));
        let pings = systemd.pings();
        assert!((90..=91).contains(&pings), "a ping every 20 s: {pings}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_stop_that_hangs_still_restarts_the_node() {
    let mut fake = Fake::new(stuck_after_a_minute);
    fake.stop_hangs = true;
    let systemd = Recorder::default();

    let stalled_at = Duration::from_secs(60) + RESTART_AFTER;
    let status = restart_when_stalled(&fake, &systemd, PING_EVERY).await;

    assert_eq!(status, STALL_EXIT);
    assert!(fake.started.elapsed() <= stalled_at + PING_EVERY + STOP_LIMIT);
}

#[test]
fn only_a_socket_systemd_names_turns_the_watchdog_on() {
    use std::ffi::OsStr;
    for value in [None, Some(""), Some("relative/notify"), Some("@")] {
        assert!(
            Notifier::from_value(value.map(OsStr::new)).is_none(),
            "{value:?}"
        );
    }
    #[cfg(unix)]
    assert!(Notifier::from_value(Some(OsStr::new("/run/systemd/notify"))).is_some());
}

#[cfg(unix)]
#[test]
fn a_ping_reaches_the_socket_systemd_listens_on() {
    use std::os::unix::net::UnixDatagram;
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("notify");
    let systemd = UnixDatagram::bind(&path).expect("bind");
    let notifier = Notifier::from_value(Some(path.as_os_str())).expect("a socket");

    notifier.notify("WATCHDOG=1");

    let mut got = [0u8; 64];
    let n = systemd.recv(&mut got).expect("received");
    assert_eq!(&got[..n], b"WATCHDOG=1");
}

#[cfg(target_os = "linux")]
#[test]
fn a_ping_reaches_an_abstract_socket() {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixDatagram};
    let name = format!("aura-notify-test-{}", std::process::id());
    let addr = SocketAddr::from_abstract_name(name.as_bytes()).expect("name");
    let systemd = UnixDatagram::bind_addr(&addr).expect("bind");
    let notifier =
        Notifier::from_value(Some(std::ffi::OsStr::new(&format!("@{name}")))).expect("a socket");

    notifier.notify(&format!("WATCHDOG_USEC={WATCHDOG_USEC}"));

    let mut got = [0u8; 64];
    let n = systemd.recv(&mut got).expect("received");
    assert_eq!(&got[..n], b"WATCHDOG_USEC=120000000");
}
