use super::*;

#[test]
fn a_poll_means_one_of_the_rows_states() {
    let cases = [
        (None, false, false, RunnerState::Starting),
        (Some(LinkState::Runner), true, false, RunnerState::Landing),
        (Some(LinkState::Runner), false, false, RunnerState::Idle),
        (
            Some(LinkState::Runner),
            false,
            true,
            RunnerState::Hibernated,
        ),
        (
            Some(LinkState::Unreachable { misses: 1 }),
            true,
            false,
            RunnerState::Unreachable,
        ),
        (
            Some(LinkState::HandingBack),
            false,
            false,
            RunnerState::HandingBack,
        ),
        (Some(LinkState::Stopped), false, false, RunnerState::Stopped),
    ];
    for (link, busy, asleep, state) in cases {
        assert_eq!(
            state_of(link, busy, asleep),
            state,
            "{link:?} {busy} {asleep}"
        );
    }
}

#[test]
fn the_row_shows_the_machine_its_state_and_its_costs() {
    let mut shown = Shown::new("aura-harness".to_string());
    let starting = shown.row();
    assert_eq!(starting.state, "starting");
    assert!(starting.per_hour.is_empty() && starting.machine.is_empty());

    shown.started(
        "aura-queue-1a2b3c4d".to_string(),
        MachineSize::S16x64,
        &PriceRates::boxd_list(),
    );
    shown.observe(RunnerState::Landing);
    let landing = shown.row();
    assert_eq!(landing.machine, "aura-queue-1a2b3c4d");
    assert_eq!(landing.size, "16x64");
    assert_eq!(landing.state, "landing");
    assert!(landing.per_hour.starts_with('€') && landing.per_hour.ends_with("/h"));
    assert!(landing.today.ends_with(" today"));

    shown.stopped();
    assert!(shown.is_stopped());
    shown.observe(RunnerState::Landing);
    assert_eq!(shown.row().state, "stopped: the hub lands", "a stop sticks");
}

#[test]
fn a_failed_start_shows_until_the_runner_is_up() {
    let mut shown = Shown::new("aura-harness".to_string());
    shown.start_failed();
    assert_eq!(shown.row().state, "can't start: merges wait");
    shown.observe(state_of(None, true, false));
    assert_eq!(
        shown.row().state,
        "can't start: merges wait",
        "still not up"
    );
    assert!(
        shown.line().contains("/cloud stop-runner"),
        "{}",
        shown.line()
    );

    shown.started(
        "aura-queue-1a2b3c4d".to_string(),
        MachineSize::S8x32,
        &PriceRates::boxd_list(),
    );
    shown.observe(state_of(Some(LinkState::Runner), true, false));
    assert_eq!(shown.row().state, "landing");
    assert_eq!(
        shown.line(),
        "Merges are tested and land on the cloud runner aura-queue-1a2b3c4d."
    );
}

#[test]
fn the_queue_tab_says_why_merges_wait_and_where_they_land() {
    let mut shown = Shown::new("aura-harness".to_string());
    assert!(shown.line().contains("starting; they wait for it"));
    shown.started(
        "aura-queue-1a2b3c4d".to_string(),
        MachineSize::S8x32,
        &PriceRates::boxd_list(),
    );
    shown.observe(RunnerState::Unreachable);
    assert_eq!(shown.row().state, "unreachable: merges wait");
    assert!(shown
        .line()
        .starts_with("The cloud runner aura-queue-1a2b3c4d can't be reached; merges wait for it."));
    shown.stopped();
    assert_eq!(
        shown.line(),
        "The cloud runner is stopped; merges land on this computer."
    );
}

#[test]
fn a_runner_the_user_stopped_starts_again_only_when_asked() {
    let mut shown = Shown::new("aura-harness".to_string());
    shown.stopped();
    assert!(shown.is_stopped());
    assert!(!shown.facts().stoppable, "stopped already");
    assert!(
        !shown.line().contains("tried again"),
        "the app never starts it on its own: {}",
        shown.line()
    );
    shown.resumed();
    assert!(!shown.is_stopped());
    assert_eq!(shown.row().state, "starting");
}

#[test]
fn a_runner_taking_the_queue_back_says_this_computer_finishes_first() {
    let mut shown = Shown::new("aura-harness".to_string());
    shown.machine = Some("aura-queue-1".to_string());
    shown.observe(RunnerState::HandingBack);
    assert!(
        shown.line().contains("hands the queue back"),
        "{}",
        shown.line()
    );
    assert_eq!(shown.says().title, "Handing the queue back to aura-queue-1");
    assert!(shown.liveness().hub_lands);
}

#[test]
fn its_member_row_says_where_merges_land_or_in_red_why_they_wait() {
    let mut shown = Shown::new("aura-harness".to_string());
    assert!(shown.says().busy, "starting");
    shown.machine = Some("aura-queue-1".to_string());
    shown.observe(RunnerState::Landing);
    assert_eq!(shown.says().title, "Landing on aura-queue-1");
    assert!(shown.says().busy);
    shown.observe(RunnerState::Idle);
    assert!(
        !shown.says().busy,
        "idle is not busy, though its line is the same"
    );
    shown.observe(RunnerState::Unreachable);
    assert_eq!(
        shown.says().error.as_deref(),
        Some("aura-queue-1 can't be reached; merges wait")
    );
    shown.stopped();
    assert_eq!(shown.says().title, "On this computer; runner stopped");
    assert_eq!(shown.says().error, None);
}

#[test]
fn a_runner_in_trouble_says_what_the_app_does_until_it_lands_again() {
    let mut shown = Shown::new("aura-harness".to_string());
    shown.machine = Some("aura-queue-1".to_string());
    shown.observe(RunnerState::Landing);
    let note = "The cloud runner aura-queue-1: its lease ran out. Starting it afresh".to_string();
    shown.troubled(Some(note.clone()));
    assert_eq!(shown.line(), note);
    assert_eq!(shown.says().error.as_deref(), Some(note.as_str()));
    shown.troubled(None);
    assert_eq!(
        shown.line(),
        "Merges are tested and land on the cloud runner aura-queue-1."
    );
    shown.troubled(Some(note));
    shown.stopped();
    assert_eq!(
        shown.line(),
        "The cloud runner is stopped; merges land on this computer.",
        "the user's stop ends the trouble note"
    );
}

#[test]
fn the_build_label_says_the_commit_and_whether_it_is_behind() {
    let build = |git_sha: Option<&str>, outdated| RunnerBuild {
        git_sha: git_sha.map(str::to_string),
        outdated,
    };
    let ours = Some("2e0123be9d98");
    let cases = [
        (
            build(Some("0cc721d3a1e4"), false),
            ours,
            "build 0cc721d3a1e4",
        ),
        (
            build(Some("0cc721d3a1e4"), true),
            ours,
            "build 0cc721d3a1e4, not this app's 2e0123be9d98",
        ),
        (
            build(Some("0cc721d3a1e4"), true),
            None,
            "build 0cc721d3a1e4, not this app's",
        ),
        (
            build(Some("2e0123be9d98"), true),
            ours,
            "build 2e0123be9d98, another binary than this app's",
        ),
        (build(None, false), ours, "build unknown"),
        (
            build(None, true),
            ours,
            "build unknown, not this app's 2e0123be9d98",
        ),
    ];
    for (build, ours, label) in cases {
        assert_eq!(build.label(ours), label, "{build:?} {ours:?}");
    }
}

#[test]
fn the_row_shows_the_build_once_the_runner_is_linked() {
    let mut shown = Shown::new("aura-harness".to_string());
    assert_eq!(shown.row().build, "", "not linked yet");
    shown.built(RunnerBuild {
        git_sha: Some("0cc721d3a1e4".to_string()),
        outdated: false,
    });
    shown.started(
        "aura-queue-8ca31cee".to_string(),
        MachineSize::S16x64,
        &PriceRates::boxd_list(),
    );
    assert_eq!(shown.row().build, "build 0cc721d3a1e4");
    shown.built(RunnerBuild {
        git_sha: Some("0cc721d3a1e4".to_string()),
        outdated: true,
    });
    assert!(
        shown.row().build.starts_with("build 0cc721d3a1e4, "),
        "behind: {}",
        shown.row().build
    );
}

#[test]
fn a_runner_the_hub_rebuilt_past_shows_it_is_behind() {
    let mut shown = Shown::new("aura-harness".to_string());
    shown.fell_behind();
    assert_eq!(shown.row().build, "", "nothing linked: nothing to show");
    shown.built(RunnerBuild {
        git_sha: Some("37271e947176".to_string()),
        outdated: false,
    });
    shown.fell_behind();
    assert!(
        shown.row().build.starts_with("build 37271e947176, "),
        "{}",
        shown.row().build
    );
}
