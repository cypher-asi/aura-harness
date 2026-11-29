use super::*;
use crate::events::{BenchArm, BenchLiveRun, BenchRun};
use chrono::TimeZone;

/// The clock the tests read.
fn now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2024, 11, 27, 20, 31, 0).unwrap()
}

fn ms_before(secs: i64) -> u64 {
    u64::try_from((now() - chrono::Duration::seconds(secs)).timestamp_millis()).unwrap()
}

fn arm(label: &str) -> BenchArm {
    BenchArm {
        label: label.to_string(),
        ..BenchArm::default()
    }
}

fn view(status: BenchStatus) -> BenchView {
    BenchView {
        name: "Compare #3".to_string(),
        title: "fix the parser".to_string(),
        source: "prompt".to_string(),
        status,
        arms: [arm("gate"), arm("claude/claude-opus-5-5")],
        ..BenchView::default()
    }
}

fn run(name: &str, agent: &str) -> BenchRun {
    BenchRun {
        name: name.to_string(),
        agent_id: agent.to_string(),
        ..BenchRun::default()
    }
}

#[test]
fn a_benchmarks_dot_says_how_it_stands() {
    assert_eq!(bench_dot(&view(BenchStatus::Running)), StatusDot::Waiting);
    let mut running = view(BenchStatus::Running);
    running.live.push(BenchLiveRun::default());
    assert_eq!(bench_dot(&running), StatusDot::Busy);
    let mut done = view(BenchStatus::Done);
    done.runs.push(run("a-1", "r1"));
    assert_eq!(bench_dot(&done), StatusDot::Ok);
    assert_eq!(
        bench_dot(&view(BenchStatus::Applied("a-1".into()))),
        StatusDot::Ok
    );
    done.runs.push(BenchRun {
        check_passed: Some(false),
        ..run("b-1", "r2")
    });
    assert_eq!(bench_dot(&done), StatusDot::Failed);
    let mut errored = view(BenchStatus::Done);
    errored.runs.push(BenchRun {
        error: Some("timed out".into()),
        ..run("a-1", "r1")
    });
    assert_eq!(bench_dot(&errored), StatusDot::Failed);
    assert_eq!(bench_dot(&view(BenchStatus::Cancelled)), StatusDot::Off);
    assert_eq!(bench_dot(&view(BenchStatus::Dismissed)), StatusDot::Off);
}

#[test]
fn a_benchmarks_detail_is_its_arms_result_and_when() {
    let mut bench = view(BenchStatus::Done);
    bench.started_ms = ms_before(2 * 3600 + 60);
    bench.arms[0].runs = 5;
    bench.arms[1].runs = 5;
    bench.arms[0].finished = 3;
    bench.arms[1].finished = 1;
    assert_eq!(
        bench_detail(&bench, &now()),
        "gate vs opus-5-5 · 4/10 runs · 2 h ago"
    );
    bench.arms[0].checks_run = 5;
    bench.arms[1].checks_run = 5;
    bench.arms[0].checks_passed = 4;
    bench.arms[1].checks_passed = 3;
    assert!(bench_detail(&bench, &now()).contains("· checks 7/10 ·"));
    bench.arms[0].judge_wins = 3;
    bench.arms[0].judge_losses = 1;
    bench.arms[1].judge_wins = 1;
    assert!(bench_detail(&bench, &now()).contains("· A 3–1 B ·"));
    // No arms' labels, no runs, no time: nothing to say.
    assert_eq!(bench_detail(&BenchView::default(), &now()), "");
}

fn agent(id: &str, name: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        ..AgentSummary::default()
    }
}

#[test]
fn an_agents_detail_says_what_its_arm_or_run_did() {
    let mut bench = view(BenchStatus::Running);
    bench.arms[1].runs = 2;
    bench.arms[1].finished = 1;
    bench.arms[1].checks_run = 1;
    bench.arms[1].checks_passed = 1;
    let arm_b = agent("ab", "B · opus-5-5");
    assert_eq!(
        agent_detail(&bench, &arm_b, true, &now()),
        "1/2 runs · checks 1/1"
    );
    assert_eq!(agent_code(&bench, &arm_b, true), Some("B"));

    bench.runs.push(BenchRun {
        check_passed: Some(true),
        cost_usd: 0.412,
        ..run("b-1", "r1")
    });
    let ended = AgentSummary {
        last_active_ms: Some(ms_before(3 * 3600)),
        ..agent("r1", "b-1 · fix the parser")
    };
    assert_eq!(
        agent_detail(&bench, &ended, false, &now()),
        "✓ check · $0.41 · 3 h ago"
    );
    assert_eq!(agent_code(&bench, &ended, false), Some("b-1"));

    bench.live.push(BenchLiveRun {
        name: "b-2".to_string(),
        model: Some("claude/claude-opus-5-5".to_string()),
        ..BenchLiveRun::default()
    });
    let live = agent("r2", "b-2 · fix the parser");
    assert_eq!(
        agent_detail(&bench, &live, false, &now()),
        "running · opus-5-5"
    );

    let scout = AgentSummary {
        title: Some("Write the escape tests".to_string()),
        last_active_ms: Some(ms_before(30)),
        ..agent("sc", "scout")
    };
    assert_eq!(
        agent_detail(&bench, &scout, false, &now()),
        "Write the escape tests · just now"
    );
    assert_eq!(agent_code(&bench, &scout, false), None);
}
