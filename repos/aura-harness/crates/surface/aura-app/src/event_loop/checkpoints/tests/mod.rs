//! The book, the settings, the guard's decision and the restore note,
//! on fixed clocks.

use super::book::CheckpointBook;
use super::config::CheckpointConfig;
use super::guard::{decide, Passed, Transition};
use super::restore::note_of;
use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::{FailKind, Failed, Restore, RestoreState, Saved};

mod archive;

const MIN: u64 = 60_000;

fn failed(kind: FailKind, read: bool) -> Failed {
    let listed = |line: &str| -> Box<[String]> {
        if read {
            vec![line.to_string()].into()
        } else {
            Box::default()
        }
    };
    Failed {
        branch: read.then(|| "aura/x".to_string()),
        ahead: listed("a1 work"),
        dirty: listed(" M a.rs"),
        ..Failed::new(kind, "fatal: Authentication failed")
    }
}

fn saved(sha: &str, ahead: usize) -> Saved {
    Saved {
        sha: sha.into(),
        ahead: (0..ahead).map(|n| format!("c{n}")).collect(),
        ..Saved::default()
    }
}

#[test]
fn work_is_at_risk_after_the_limit_or_repeated_failures() {
    let book = CheckpointBook::default();
    let member = AgentId::new([7; 32]);
    let config = CheckpointConfig::default();
    let t0 = 1_000 * MIN;
    book.record(member, &Ok(saved("abc", 2)), t0, config);
    let entry = book.entry(member).unwrap();
    assert!(!entry.at_risk(t0 + 60 * MIN, false), "covered and idle");
    assert!(
        entry.at_risk(t0 + 31 * MIN, true),
        "covered, but working for 31 min since"
    );
    assert!(!entry.at_risk(t0 + 29 * MIN, true));

    book.record(
        member,
        &Err(failed(FailKind::Network, true)),
        t0 + MIN,
        config,
    );
    let entry = book.entry(member).unwrap();
    assert!(!entry.at_risk(t0 + 30 * MIN, false), "unsaved for 29 min");
    assert!(entry.at_risk(t0 + 32 * MIN, false), "unsaved for 31 min");

    book.record(
        member,
        &Err(failed(FailKind::Network, true)),
        t0 + 2 * MIN,
        config,
    );
    book.record(
        member,
        &Err(failed(FailKind::Network, true)),
        t0 + 3 * MIN,
        config,
    );
    assert!(
        book.entry(member).unwrap().at_risk(t0 + 4 * MIN, false),
        "3 failures in a row"
    );

    book.record(member, &Ok(saved("def", 0)), t0 + 5 * MIN, config);
    let entry = book.entry(member).unwrap();
    assert_eq!((entry.failures, entry.covered), (0, true));
    let json = book.json(member, t0 + 6 * MIN, false).unwrap();
    assert_eq!(json["ahead"], 0);
    assert_eq!(json["last_checkpoint"], "def");
    assert_eq!(json["at_risk"], false);
}

#[test]
fn a_newly_flagged_file_is_reported_once() {
    let book = CheckpointBook::default();
    let member = AgentId::new([8; 32]);
    let flagged = Saved {
        flagged: vec!["keys.pem".into()],
        ..saved("abc", 0)
    };
    let config = CheckpointConfig::default();
    assert_eq!(
        book.record(member, &Ok(flagged.clone()), 1, config),
        ["keys.pem"]
    );
    assert!(book.record(member, &Ok(flagged), 2, config).is_empty());
}

#[test]
fn settings_parse_with_defaults_for_what_they_leave_out() {
    let config = CheckpointConfig::parse("interval_minutes = 5\nat_risk_minutes = 0\n").unwrap();
    assert_eq!(config.interval_minutes, 5);
    assert_eq!(config.at_risk_minutes, 1, "at least a minute");
    assert_eq!(config.max_checkpoint_mb, 100);
    assert_eq!(config.keep_days, 7);
    assert!(CheckpointConfig::parse("nonsense = 1").is_err());
    let dir = tempfile::TempDir::new().unwrap();
    assert_eq!(
        CheckpointConfig::load(dir.path()),
        CheckpointConfig::default()
    );
}

#[test]
fn a_move_is_blocked_unless_saved_clean_or_the_loss_is_accepted() {
    let moved = Transition::Move;
    assert_eq!(decide(None, moved, false), Ok(Passed::NotChecked));
    assert!(matches!(
        decide(Some(Ok(saved("a", 1))), moved, false),
        Ok(Passed::Saved(_))
    ));
    let clean = Failed {
        branch: Some("aura/x".into()),
        ..Failed::new(FailKind::Auth, "denied")
    };
    assert_eq!(
        decide(Some(Err(clean)), moved, false),
        Ok(Passed::NothingToLose)
    );

    let blocked = decide(Some(Err(failed(FailKind::Auth, true))), moved, false).unwrap_err();
    assert_eq!(blocked.transition, moved);
    let said = super::unsaved_text(&blocked.failed);
    assert!(said.contains("1 unpushed commit(s): a1 work"), "{said}");
    assert!(said.contains("1 changed file(s): M a.rs"), "{said}");
    let unread = decide(Some(Err(failed(FailKind::Network, false))), moved, false).unwrap_err();
    let said = super::unsaved_text(&unread.failed);
    assert!(said.contains("couldn't be read"), "{said}");
    assert!(matches!(
        decide(Some(Err(failed(FailKind::Auth, true))), moved, true),
        Ok(Passed::LossAccepted(_))
    ));
}

/// What an archive that went ahead says: the work, where it still is,
/// and nothing that sends anyone to the user.
#[test]
fn what_an_archive_couldnt_save_names_the_work_and_where_it_still_is() {
    use super::unsaved::{Held, Unsaved};
    let what = super::unsaved_text(&failed(FailKind::Auth, true));
    let local = Unsaved {
        what: what.clone(),
        held: Held::Worktree,
    };
    let note = local.note();
    assert!(
        note.starts_with("Archived with work not saved: its work couldn't be saved (auth:"),
        "{note}"
    );
    for part in [
        "1 unpushed commit(s): a1 work",
        "1 changed file(s): M a.rs",
        "its worktree and on its branch on this computer",
        "`recover_work`",
    ] {
        assert!(note.contains(part), "{part}: {note}");
    }
    let cloud = Unsaved {
        what,
        held: Held::Machine("aura-rus1034-ab12".into()),
    };
    let said = cloud.sentence();
    assert!(
        said.contains("Its machine aura-rus1034-ab12 is copied home next"),
        "{said}"
    );
    for asks in ["accept_loss", "Ask the user", "again", "y to confirm"] {
        assert!(!note.contains(asks) && !said.contains(asks), "{asks}");
    }
}

/// A checkpoint that was confirmed but left files out is not all saved.
#[test]
fn files_a_confirmed_checkpoint_left_out_count_as_not_saved() {
    use super::unsaved::left_out;
    assert_eq!(left_out(&saved("abcdef0123456789", 2)), None);
    let partial = Saved {
        skipped: vec!["big.bin".into(), "dump.sql".into()],
        ..saved("abcdef0123456789", 0)
    };
    let said = left_out(&partial).unwrap();
    assert!(said.contains("abcdef01"), "{said}");
    assert!(
        said.contains("left out 2 untracked file(s): big.bin; dump.sql"),
        "{said}"
    );
}

#[test]
fn a_restore_note_names_the_checkpoint_its_time_and_what_changed() {
    let restore = Restore {
        sha: Some("0123456789abcdef".into()),
        at_ms: Some(10 * MIN),
        branch: Some("aura/task-ab12".into()),
        head: Some("aaaaaaaa11".into()),
        replaced: Some("bbbbbbbb22".into()),
        ahead: vec!["a".into(), "b".into(), "c".into()],
        files: vec!["README.md".into(), "lib.rs".into()],
        ..Restore::only(RestoreState::Restored, "restored")
    };
    let note = note_of(&restore, 17 * MIN).unwrap();
    for part in [
        "checkpoint 01234567 taken 7 min ago",
        "branch aura/task-ab12 at aaaaaaaa",
        "3 commit(s) not on origin and 2 uncommitted file(s) (README.md, lib.rs)",
        "was at bbbbbbbb before; the checkpoint is newer",
    ] {
        assert!(note.contains(part), "{part}: {note}");
    }
    assert_eq!(
        note_of(&Restore::only(RestoreState::AlreadyThere, "x"), 0),
        None
    );
    assert_eq!(
        note_of(&Restore::only(RestoreState::NoCheckpoint, "x"), 0),
        None
    );
}

#[test]
fn only_new_landings_are_cleaned_once_with_the_exact_queued_head() {
    use aura_exec_merge_queue::{MergeEntry, MergeStatus};
    use std::path::Path;

    let landings = super::cleanup::Landings::default();
    let repo = Path::new("/repo");
    let other = Path::new("/other");
    let entry = |id: &str, head: &str, status: MergeStatus| -> MergeEntry {
        serde_json::from_value(serde_json::json!({
            "id": id, "branch": "aura/task", "head": head, "origin": {},
            "status": status, "enqueued_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap()
    };
    let old = entry("q1", "aaa", MergeStatus::Merged);
    let queued = entry("q2", "bbb", MergeStatus::Queued);
    assert!(landings.new_landings(repo, &[old, queued]).is_empty());
    assert!(landings.new_landings(other, &[]).is_empty());

    let entries = [
        entry("q1", "aaa", MergeStatus::Merged),
        entry("q2", "bbb", MergeStatus::Merged),
        entry("q3", "ccc", MergeStatus::Merged),
        entry("q4", "ddd", MergeStatus::Queued),
    ];
    assert_eq!(
        landings.new_landings(repo, &entries),
        [
            ("aura/task".into(), "bbb".into()),
            ("aura/task".into(), "ccc".into()),
        ]
    );
    assert!(landings.new_landings(repo, &entries).is_empty());
    assert_eq!(
        landings.new_landings(other, &entries[..1]),
        [("aura/task".into(), "aaa".into())]
    );
}

#[test]
fn the_recovery_window_ends_after_keep_days() {
    use super::config::past_window;
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-06T12:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let ago = |hours: i64| Some(now - chrono::Duration::hours(hours));
    let cases = [
        ("no archive time", None, 7, true),
        ("inside the window", ago(6 * 24), 7, false),
        ("an hour short", ago(7 * 24 - 1), 7, false),
        ("exactly at the end", ago(7 * 24), 7, true),
        ("past it", ago(8 * 24), 7, true),
        ("no window", ago(0), 0, true),
        ("a huge window", ago(365 * 24), u64::MAX, false),
    ];
    for (what, at, keep, past) in cases {
        assert_eq!(past_window(at, keep, now), past, "{what}");
    }
}

#[test]
fn the_book_keeps_the_last_tip_it_read() {
    let book = CheckpointBook::default();
    let member = AgentId::new([9; 32]);
    let config = CheckpointConfig::default();
    let tip = Saved {
        head: "1111111111".into(),
        ..saved("abc", 1)
    };
    book.record(member, &Ok(tip), 1, config);
    assert_eq!(
        book.entry(member).unwrap().head.as_deref(),
        Some("1111111111")
    );
    let unread = Failed::new(FailKind::Network, "down");
    book.record(member, &Err(unread), 2, config);
    assert_eq!(
        book.entry(member).unwrap().head.as_deref(),
        Some("1111111111"),
        "a failure that read nothing keeps it"
    );
    let read = Failed {
        branch: Some("aura/x".into()),
        head: Some("2222222222".into()),
        ..Failed::new(FailKind::Auth, "denied")
    };
    book.record(member, &Err(read), 3, config);
    assert_eq!(
        book.entry(member).unwrap().head.as_deref(),
        Some("2222222222")
    );
}

#[test]
fn a_machine_left_without_a_copy_is_kept_when_its_work_isnt_saved() {
    use super::config::{machine_end, KeepMachines};
    use aura_engine_cloud::fleet::MachineEnd;
    let week = MachineEnd::Keep(std::time::Duration::from_secs(7 * 24 * 3600));
    let with = |keep_machines, keep_days| CheckpointConfig {
        keep_machines,
        keep_days,
        ..CheckpointConfig::default()
    };
    let cases = [
        (
            "unsaved, not covered",
            with(KeepMachines::Unsaved, 7),
            false,
            week,
        ),
        (
            "unsaved, covered",
            with(KeepMachines::Unsaved, 7),
            true,
            MachineEnd::Destroy,
        ),
        ("all, covered", with(KeepMachines::All, 7), true, week),
        (
            "none",
            with(KeepMachines::None, 7),
            false,
            MachineEnd::Destroy,
        ),
        (
            "no window",
            with(KeepMachines::All, 0),
            false,
            MachineEnd::Destroy,
        ),
    ];
    for (what, config, covered, end) in cases {
        assert_eq!(machine_end(&config, covered), end, "{what}");
    }
    let parsed = CheckpointConfig::parse("keep_machines = \"all\"\n").unwrap();
    assert_eq!(parsed.keep_machines, KeepMachines::All);
    assert_eq!(
        CheckpointConfig::default().keep_machines,
        KeepMachines::Unsaved
    );
    assert!(CheckpointConfig::parse("keep_machines = \"some\"\n").is_err());
}
