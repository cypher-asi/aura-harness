//! Shadow decisions only. Neither queue ownership nor the configured
//! allowance is available here. Never use these samples as a permit.
use super::{host::Host, Duration, Interval};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Advice {
    #[default]
    Static,
    Reduce,
    Hold,
}

#[derive(Default)]
pub(super) struct Observer {
    high: u8,
    severe: bool,
    healthy: Option<Duration>,
    advice: Advice,
    last: Duration,
}

impl Observer {
    pub(super) fn observe(&mut self, at: Duration, ui: Interval, host: Host) -> Advice {
        let gap = at - self.last;
        self.last = at;
        if gap > Duration::from_secs(4) {
            self.high = 0;
            self.severe = false;
            self.healthy = None;
        }
        let latency = ui.late_us.max(ui.input_ack_us).max(ui.drain_us);
        let severe = latency > 500_000;
        let repeated = severe && self.severe;
        self.severe = severe;
        let cpu = host.cpu_pct.is_some_and(|v| v > 85) && latency > 50_000;
        let paging =
            host.available_pct.is_some_and(|v| v < 10) && host.swap_in_pages.is_some_and(|v| v > 0);
        let disk = host.io_stall_us.is_some_and(|v| v > 200_000) && ui.backlog > 0;
        let active =
            ui.commands > 0 || ui.input_ack_us > 0 || ui.backlog > 0 || ui.late_us > 50_000;
        self.high = if active && (cpu || paging || disk) {
            self.high.saturating_add(1)
        } else {
            0
        };
        if repeated {
            self.advice = Advice::Hold;
        } else if self.high >= 3 && self.advice == Advice::Static {
            self.advice = Advice::Reduce;
        } else if host.cpu_pct.is_none() && host.available_pct.is_none() && !severe {
            self.advice = Advice::Static;
        }
        let recovered = latency < 30_000
            && host.cpu_pct.is_some_and(|v| v < 70)
            && host.available_pct.is_some_and(|v| v > 15)
            && host.io_stall_us.unwrap_or(0) < 50_000;
        if recovered {
            if at - *self.healthy.get_or_insert(at) >= Duration::from_secs(30) {
                self.advice = if self.advice == Advice::Hold {
                    Advice::Reduce
                } else {
                    Advice::Static
                };
                self.healthy = Some(at);
            }
        } else {
            self.healthy = None;
        }
        self.advice
    }
}

#[test]
fn sustained_load_repeated_stalls_and_gradual_recovery() {
    let mut observer = Observer::default();
    let mut sample = |seconds, cpu, delay| {
        observer.observe(
            Duration::from_secs(seconds),
            Interval {
                late_us: delay,
                ..Interval::default()
            },
            Host {
                cpu_pct: Some(cpu),
                available_pct: Some(50),
                ..Host::default()
            },
        )
    };
    for t in [2, 4, 6] {
        assert_eq!(sample(t, 90, 0), Advice::Static);
    }
    for t in [8, 10] {
        assert_eq!(sample(t, 90, 60_000), Advice::Static);
    }
    assert_eq!(sample(12, 90, 60_000), Advice::Reduce);
    assert_eq!(sample(14, 90, 600_000), Advice::Reduce);
    assert_eq!(sample(16, 90, 600_000), Advice::Hold);
    for t in (18..48).step_by(2) {
        assert_eq!(sample(t, 60, 0), Advice::Hold);
    }
    for t in (48..78).step_by(2) {
        assert_eq!(sample(t, 60, 0), Advice::Reduce);
    }
    assert_eq!(sample(78, 60, 0), Advice::Static);
}

#[test]
fn paging_and_disk_require_corroboration() {
    for host in [
        Host {
            available_pct: Some(5),
            swap_in_pages: Some(3),
            ..Host::default()
        },
        Host {
            io_stall_us: Some(250_000),
            ..Host::default()
        },
    ] {
        let mut observer = Observer::default();
        for t in [2, 4, 6] {
            assert_eq!(
                observer.observe(Duration::from_secs(t), Interval::default(), host),
                Advice::Static
            );
        }
        let busy = Interval {
            backlog: 1,
            ..Interval::default()
        };
        for t in [8, 10] {
            assert_eq!(
                observer.observe(Duration::from_secs(t), busy, host),
                Advice::Static
            );
        }
        assert_eq!(
            observer.observe(Duration::from_secs(12), busy, host),
            Advice::Reduce
        );
        assert_eq!(
            observer.observe(Duration::from_secs(14), busy, Host::default()),
            Advice::Static
        );
    }
}
