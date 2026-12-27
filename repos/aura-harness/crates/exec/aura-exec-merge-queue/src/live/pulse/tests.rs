use super::procs::{parse_cmdline, parse_stat, parse_uptime, Group, Proc};
use super::sample::{test_of, Sampler};
use super::*;
use crate::live::{Feed, LiveKind};

/// A `/proc/<pid>/stat` line of process `comm` in group `pgrp`, in state
/// `state`, with `cpu` ticks used and started at `start` ticks.
fn stat_line(comm: &str, state: char, pgrp: u32, cpu: u64, start: u64) -> String {
    // pid (comm) state ppid pgrp session tty tpgid flags minflt cminflt
    // majflt cmajflt utime stime cutime cstime priority nice threads
    // itrealvalue starttime …
    format!("42 ({comm}) {state} 1 {pgrp} 1 0 -1 0 0 0 0 0 {cpu} 0 0 0 20 0 1 0 {start} 0 0")
}

fn proc_of(comm: &str, args: &[&str], cpu: u64, start: u64) -> Proc {
    Proc {
        comm: comm.to_string(),
        state: 'S',
        cpu_ticks: cpu,
        start_ticks: start,
        args: args.iter().map(ToString::to_string).collect(),
    }
}

fn watched(compiled: u32, finished: u32) -> Watched {
    Watched {
        command: "bash .aura/queue-check.sh test".to_string(),
        group: Some(7),
        counts: LogCounts {
            compiled,
            finished,
            slow: Vec::new(),
        },
    }
}

/// A check's group at `uptime` ticks: its shell, cargo and one nextest
/// test process, which have used `cpu` ticks in all.
fn group(cpu: u64, uptime: u64) -> Group {
    Group {
        procs: vec![
            proc_of("bash", &["bash", ".aura/queue-check.sh", "test"], 0, 100),
            proc_of(
                "cargo",
                &[
                    "/home/u/.cargo/bin/cargo",
                    "nextest",
                    "run",
                    "-p",
                    "aura-app",
                ],
                cpu,
                200,
            ),
            proc_of(
                "aura_app-0123456",
                &[
                    "/w/target/debug/deps/aura_app-0123456789abcdef",
                    "--exact",
                    "tests::hangs",
                    "--nocapture",
                ],
                0,
                1_000,
            ),
        ],
        uptime_ticks: uptime,
    }
}

#[test]
fn a_stat_line_is_read_past_a_name_holding_spaces_and_parentheses() {
    let stat = parse_stat(&stat_line("tokio (worker) 1", 'R', 9, 250, 4_000)).unwrap();
    assert_eq!(stat.comm, "tokio (worker) 1");
    assert_eq!(stat.state, 'R');
    assert_eq!(stat.pgrp, 9);
    assert_eq!(stat.cpu_ticks, 250);
    assert_eq!(stat.start_ticks, 4_000);
    assert_eq!(parse_stat("42 (cut"), None);
}

#[test]
fn uptime_and_command_lines_are_read() {
    assert_eq!(parse_uptime("12345.67 54321.00\n"), Some(1_234_567));
    assert_eq!(parse_uptime("10.5 1.0"), Some(1_050));
    assert_eq!(parse_uptime("12 1"), Some(1_200));
    assert_eq!(
        parse_cmdline(b"cargo\0nextest\0run\0"),
        ["cargo", "nextest", "run"]
    );
}

#[test]
fn a_test_process_names_its_test_or_its_binary() {
    let args = |args: &[&str]| args.iter().map(ToString::to_string).collect::<Vec<_>>();
    let binary = "/w/target/debug/deps/aura_app-0123456789abcdef";
    let cases: [(&[&str], Option<&str>); 6] = [
        (
            &[binary, "--exact", "tests::one", "--nocapture"],
            Some("aura_app tests::one"),
        ),
        (
            &[binary, "tests::one", "--exact", "--nocapture"],
            Some("aura_app tests::one"),
        ),
        (&[binary], Some("aura_app")),
        (&[binary, "--list", "--format", "terse"], None),
        (&["/usr/bin/rustc", "--crate-name", "aura"], None),
        (&["/w/target/debug/deps/build-script", "--exact", "x"], None),
    ];
    for (given, expected) in cases {
        assert_eq!(test_of(&args(given)).as_deref(), expected, "{given:?}");
    }
}

#[test]
fn a_silent_check_using_cpu_is_moving() {
    let mut sampler = Sampler::default();
    let start = Instant::now();
    sampler.pulse(&watched(0, 0), Some(&group(1_000, 10_000)), start);
    let later = start + Duration::from_secs(600);
    // 60 s of CPU over 10 minutes: busy compiling, though nothing printed.
    let pulse = sampler.pulse(&watched(0, 0), Some(&group(7_000, 70_000)), later);
    assert_eq!(pulse.alive, Some(true));
    assert_eq!(pulse.idle_secs, 0);
    assert_eq!(pulse.processes, 3);
    assert_eq!(pulse.cpu_secs, 70);
    assert_eq!(
        pulse.running.as_deref(),
        Some("cargo nextest run -p aura-app")
    );
}

#[test]
fn an_alive_check_using_no_cpu_goes_idle_and_names_its_longest_test() {
    let mut sampler = Sampler::default();
    let start = Instant::now();
    sampler.pulse(&watched(5, 10), Some(&group(1_000, 10_000)), start);
    let mut pulse = CheckPulse::default();
    for minute in 1..=6 {
        let now = start + Duration::from_secs(60 * minute);
        let uptime = 10_000 + 6_000 * minute;
        pulse = sampler.pulse(&watched(5, 10), Some(&group(1_000, uptime)), now);
    }
    assert_eq!(pulse.alive, Some(true));
    assert_eq!(pulse.idle_secs, 360);
    assert_eq!(
        pulse.tests_running,
        [RunningTest {
            name: "aura_app tests::hangs".to_string(),
            secs: (46_000 - 1_000) / 100,
        }]
    );
}

#[test]
fn a_test_finished_or_a_crate_compiled_is_moving_too() {
    let mut sampler = Sampler::default();
    let start = Instant::now();
    let flat = group(1_000, 10_000);
    sampler.pulse(&watched(5, 10), Some(&flat), start);
    let idle = sampler.pulse(
        &watched(5, 10),
        Some(&flat),
        start + Duration::from_secs(60),
    );
    assert_eq!(idle.idle_secs, 60);
    let tested = sampler.pulse(
        &watched(5, 11),
        Some(&flat),
        start + Duration::from_secs(90),
    );
    assert_eq!(tested.idle_secs, 0);
    let compiled = sampler.pulse(
        &watched(6, 11),
        Some(&flat),
        start + Duration::from_secs(200),
    );
    assert_eq!(compiled.idle_secs, 0);
    assert_eq!((compiled.compiled, compiled.tests_finished), (6, 11));
}

#[test]
fn a_check_whose_processes_are_gone_is_not_alive_and_one_unread_is_unknown() {
    let mut sampler = Sampler::default();
    let now = Instant::now();
    let mut zombies = group(500, 10_000);
    for process in &mut zombies.procs {
        process.state = 'Z';
    }
    let gone = sampler.pulse(&watched(0, 0), Some(&zombies), now);
    assert_eq!(gone.alive, Some(false));
    assert_eq!(gone.processes, 0);
    assert_eq!(gone.running, None);
    assert!(gone.tests_running.is_empty());
    let unread = sampler.pulse(&watched(0, 0), None, now);
    assert_eq!(unread.alive, None);
}

#[test]
fn a_slow_libtest_test_is_named_with_its_time() {
    let mut sampler = Sampler::default();
    let now = Instant::now();
    let mut watched = watched(0, 0);
    watched
        .counts
        .slow
        .push(("tests::waits".to_string(), now - Duration::from_secs(120)));
    let pulse = sampler.pulse(&watched, Some(&Group::default()), now);
    assert_eq!(
        pulse.tests_running,
        [RunningTest {
            name: "tests::waits".to_string(),
            secs: 180,
        }]
    );
}

#[test]
fn a_pulse_travels_as_its_own_kind() {
    let kind = LiveKind::Pulse(Pulse {
        every_secs: 15,
        check: Some(CheckPulse {
            command: "bash check.sh".to_string(),
            alive: Some(true),
            ..CheckPulse::default()
        }),
        waiting: None,
    });
    let json = serde_json::to_value(&kind).unwrap();
    assert_eq!(json["kind"], "pulse");
    assert_eq!(json["check"]["alive"], true);
    assert_eq!(serde_json::from_value::<LiveKind>(json).unwrap(), kind);
}

#[tokio::test(start_paused = true)]
async fn a_run_beats_with_its_check_until_it_ends() {
    let feed = Feed::new();
    let entry = crate::live::tests::entry("q1", "aura/x");
    feed.begin(std::slice::from_ref(&entry));
    let (_, mut heard) = feed.subscribe();
    feed.watch(Some(CheckWatch::new("bash check.sh test")));
    let event = heard.recv().await.unwrap();
    let LiveKind::Pulse(pulse) = event.kind else {
        panic!("a pulse: {event:?}");
    };
    assert_eq!(pulse.every_secs, 15);
    let check = pulse.check.unwrap();
    assert_eq!(check.command, "bash check.sh test");
    assert_eq!(check.alive, None, "its check hasn't started");
    feed.watch(None);
    let next = heard.recv().await.unwrap();
    assert_eq!(
        next.kind,
        LiveKind::Pulse(Pulse {
            every_secs: 15,
            check: None,
            waiting: None,
        })
    );
    feed.end(true);
    assert!(matches!(
        heard.recv().await.unwrap().kind,
        LiveKind::Ended { passed: true }
    ));
    tokio::time::sleep(PULSE_EVERY * 3).await;
    assert!(heard.try_recv().is_err(), "no beat after its end");
}

#[cfg(target_os = "linux")]
#[test]
fn a_real_process_group_is_read_from_proc() {
    use std::os::unix::process::CommandExt;
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    // During exec, /proc can briefly report the spawning test thread's
    // name. Wait for the fixture itself to be running before sampling it.
    let comm = format!("/proc/{}/comm", child.id());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline
        && !std::fs::read_to_string(&comm).is_ok_and(|name| name.trim() == "sleep")
    {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let group = procs::group(child.id());
    let _ = child.kill();
    let _ = child.wait();
    let group = group.unwrap();
    let [sleep] = group.procs.as_slice() else {
        panic!("one process: {group:?}");
    };
    assert_eq!(sleep.comm, "sleep");
    assert_eq!(sleep.args, ["sleep", "30"]);
    assert!(group.uptime_ticks >= sleep.start_ticks);
}

#[tokio::test(start_paused = true)]
async fn a_quiet_step_beats_with_what_it_waits_on() {
    let feed = Feed::new();
    let entry = crate::live::tests::entry("q1", "aura/x");
    feed.begin(std::slice::from_ref(&entry));
    let (_, mut heard) = feed.subscribe();
    feed.wait_on("GitHub check cargo test on PR #889");
    let status = heard.recv().await.unwrap();
    assert!(matches!(status.kind, LiveKind::Status { .. }), "{status:?}");
    let event = heard.recv().await.unwrap();
    let LiveKind::Pulse(pulse) = event.kind else {
        panic!("a pulse: {event:?}");
    };
    let waiting = pulse.waiting.unwrap();
    assert_eq!(waiting.what, "GitHub check cargo test on PR #889");
    assert_eq!(pulse.check, None, "no check runs in the land step");
    feed.end(true);
}
