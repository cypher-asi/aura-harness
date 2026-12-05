use super::super::turns::Prompt;
use super::*;
use aura_core_types::attachments::AttachmentRef;

fn agent() -> AgentId {
    AgentId::from_hex(&"ab".repeat(32)).unwrap()
}

fn prompt(text: &str) -> Work {
    Work::Prompt {
        prompt: Prompt::typed(text.to_string(), Vec::new()),
        shown: false,
    }
}

/// A harness notice saying `text`, about `topic`, `urgent` or not.
fn notice(text: &str, topic: Option<&str>, urgent: bool) -> Work {
    Work::Prompt {
        prompt: Prompt {
            topic: topic.map(str::to_string),
            urgent,
            ..Prompt::notice(text.to_string())
        },
        shown: false,
    }
}

fn queue_of(texts: &[&str]) -> WorkQueues {
    let mut queues = WorkQueues::default();
    for text in texts {
        queues.push_back(agent(), prompt(text));
    }
    queues
}

fn texts(queues: &WorkQueues) -> Vec<String> {
    queues.views(agent()).into_iter().map(|v| v.text).collect()
}

fn id_at(queues: &WorkQueues, at: usize) -> u64 {
    queues.views(agent())[at].id
}

#[test]
fn entries_get_distinct_ids_in_run_order() {
    let mut queues = queue_of(&["a", "b"]);
    queues.push_front(agent(), prompt("unseen"));
    let views = queues.views(agent());
    assert_eq!(texts(&queues), ["unseen", "a", "b"]);
    let mut ids: Vec<u64> = views.iter().map(|v| v.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3, "every entry has its own id");
}

#[test]
fn urgent_work_waits_behind_the_urgent_work_and_ahead_of_the_rest() {
    let mut queues = WorkQueues::default();
    queues.push_back(agent(), notice("reply 1", None, false));
    queues.push_back(agent(), notice("merge failed", None, true));
    queues.push_back(agent(), notice("reply 2", None, false));
    queues.push_back(agent(), prompt("the user's"));
    queues.push_front(agent(), notice("ship", None, false));
    queues.push_back(agent(), notice("would conflict", None, true));
    assert_eq!(
        texts(&queues),
        [
            "ship",
            "merge failed",
            "the user's",
            "would conflict",
            "reply 1",
            "reply 2"
        ]
    );
    let urgent: Vec<bool> = queues.views(agent()).iter().map(|v| v.urgent).collect();
    assert_eq!(urgent, [true, true, true, true, false, false]);
}

#[test]
fn a_notice_on_a_waiting_topic_takes_its_place() {
    let mut queues = WorkQueues::default();
    queues.push_back(agent(), notice("old warning", Some("merge-queue:a"), true));
    queues.push_back(agent(), notice("reply", None, false));
    let id = id_at(&queues, 0);
    queues.push_back(agent(), notice("new warning", Some("merge-queue:a"), true));
    queues.push_back(agent(), notice("other branch", Some("merge-queue:b"), true));
    assert_eq!(texts(&queues), ["new warning", "other branch", "reply"]);
    assert_eq!(id_at(&queues, 0), id, "the same entry, in its place");
    assert_eq!(queues.len(agent()), 3);
}

#[test]
fn a_topic_that_is_over_drops_what_waits_on_it() {
    let mut queues = WorkQueues::counted(QueueCounts::default());
    queues.push_back(agent(), notice("warning", Some("merge-queue:a"), true));
    queues.push_back(agent(), notice("reply", None, false));
    assert_eq!(queues.drop_topic(agent(), "merge-queue:b"), 0);
    assert_eq!(queues.drop_topic(agent(), "merge-queue:a"), 1);
    assert_eq!(texts(&queues), ["reply"]);
    assert_eq!(queues.counts.lock().unwrap().get(&agent()), Some(&1));
    assert_eq!(queues.drop_topic(agent(), "none"), 0);
    queues.pop_front(agent());
    assert_eq!(queues.drop_topic(agent(), "merge-queue:a"), 0);
    assert!(queues.is_empty());
}

#[test]
fn a_saved_queue_comes_back_in_its_own_order() {
    let mut queues = WorkQueues::default();
    queues.push_last(agent(), notice("reply", None, false));
    queues.push_last(agent(), prompt("the user's"));
    assert_eq!(texts(&queues), ["reply", "the user's"]);
    queues.push_back(agent(), notice("urgent", None, true));
    assert_eq!(texts(&queues), ["urgent", "reply", "the user's"]);
}

#[test]
fn take_front_says_when_the_work_was_queued() {
    let mut queues = queue_of(&["a"]);
    let taken = queues.take_front(agent()).expect("queued");
    assert!(taken.queued_at <= Instant::now());
    assert!(taken.urgent, "the user's own");
    assert!(queues.take_front(agent()).is_none());
}

#[test]
fn views_label_work_that_is_not_a_message() {
    let mut queues = WorkQueues::default();
    let work = [
        Work::Command {
            command: "ls -la".to_string(),
            cols: 80,
        },
        Work::Compact { focus: None },
        Work::Compact {
            focus: Some("tests".to_string()),
        },
        Work::Build { path: None },
        Work::Build {
            path: Some("plan.md".to_string()),
        },
        prompt("hi"),
    ];
    for work in work {
        queues.push_back(agent(), work);
    }
    let views = queues.views(agent());
    let shown: Vec<(&str, bool)> = views
        .iter()
        .map(|v| (v.text.as_str(), v.editable))
        .collect();
    assert_eq!(
        shown,
        [
            ("! ls -la", false),
            ("/compact", false),
            ("/compact tests", false),
            ("/build", false),
            ("/build plan.md", false),
            ("hi", true),
        ]
    );
}

#[test]
fn removing_the_last_entry_drops_the_agents_queue() {
    let mut queues = queue_of(&["only"]);
    let id = id_at(&queues, 0);
    assert!(queues.remove(agent(), id).is_some());
    assert!(queues.is_empty());
    assert_eq!(queues.len(agent()), 0);
    assert!(queues.remove(agent(), id).is_none(), "already gone");
}

#[test]
fn remove_takes_only_the_named_entry() {
    let mut queues = queue_of(&["a", "b", "c"]);
    let id = id_at(&queues, 1);
    assert!(queues.remove(agent(), id).is_some());
    assert_eq!(texts(&queues), ["a", "c"]);
}

#[test]
fn move_to_reorders_and_clamps_the_index() {
    let mut queues = queue_of(&["a", "b", "c"]);
    let c = id_at(&queues, 2);
    assert!(queues.move_to(agent(), c, 0));
    assert_eq!(texts(&queues), ["c", "a", "b"]);
    let a = id_at(&queues, 1);
    assert!(queues.move_to(agent(), a, 99));
    assert_eq!(texts(&queues), ["c", "b", "a"]);
    assert!(!queues.move_to(agent(), 12_345, 0), "unknown id");
    assert_eq!(texts(&queues), ["c", "b", "a"]);
}

#[test]
fn edit_replaces_a_message_and_keeps_its_images() {
    let mut queues = WorkQueues::default();
    let image = aura_core_types::attachments::AttachmentRef {
        upload_id: aura_core_types::attachments::UploadId::parse("1-abcdef").unwrap(),
        name: "a.png".to_string(),
        media_type: "image/png".to_string(),
        kind: aura_core_types::attachments::AttachmentKind::Image,
        bytes: 3,
        label: 1,
    };
    queues.push_back(
        agent(),
        Work::Prompt {
            prompt: Prompt::typed("old [image 1]".to_string(), vec![image]),
            shown: false,
        },
    );
    let id = id_at(&queues, 0);
    assert_eq!(
        queues.edit(agent(), id, ("new [image 1]".to_string(), Vec::new())),
        EditOutcome::Applied
    );
    assert_eq!(texts(&queues), ["new [image 1]"]);
    let Some(Work::Prompt { prompt, .. }) = queues.pop_front(agent()) else {
        panic!("the message is still queued");
    };
    assert_eq!(prompt.attachments.len(), 1);
    assert!(prompt.mentions);
}

/// An upload of `kind` numbered `label` in its message.
fn upload(kind: aura_core_types::attachments::AttachmentKind, label: usize) -> AttachmentRef {
    AttachmentRef {
        upload_id: aura_core_types::attachments::UploadId::parse(&format!("{label}-abcdef"))
            .unwrap(),
        name: format!("{label}.bin"),
        media_type: "application/octet-stream".to_string(),
        kind,
        bytes: 3,
        label,
    }
}

#[test]
fn edit_keeps_the_attachments_named_drops_the_rest_and_adds_new_ones() {
    use aura_core_types::attachments::AttachmentKind::{File, Image};
    let mut queues = WorkQueues::default();
    let had = vec![upload(Image, 1), upload(Image, 2), upload(File, 1)];
    queues.push_back(
        agent(),
        Work::Prompt {
            prompt: Prompt::typed("see [image 1] [image 2] [file 1]".to_string(), had),
            shown: false,
        },
    );
    let id = id_at(&queues, 0);
    let text = "see [image 2] [file 1] and [image 3]".to_string();
    let outcome = queues.edit(agent(), id, (text, vec![upload(Image, 3)]));
    assert_eq!(outcome, EditOutcome::Applied);
    let Some(Work::Prompt { prompt, .. }) = queues.pop_front(agent()) else {
        panic!("the message is still queued");
    };
    let chips: Vec<String> = prompt
        .attachments
        .iter()
        .filter_map(AttachmentRef::chip)
        .collect();
    assert_eq!(chips, ["[image 2]", "[file 1]", "[image 3]"]);
}

#[test]
fn edit_of_work_that_is_not_a_message_is_ignored() {
    let mut queues = WorkQueues::default();
    queues.push_back(
        agent(),
        Work::Command {
            command: "make".to_string(),
            cols: 80,
        },
    );
    let id = id_at(&queues, 0);
    assert_eq!(
        queues.edit(agent(), id, ("rm -rf /".to_string(), Vec::new())),
        EditOutcome::NotAMessage
    );
    assert_eq!(texts(&queues), ["! make"]);
    assert_eq!(
        queues.edit(agent(), id + 1, ("x".to_string(), Vec::new())),
        EditOutcome::Gone
    );
}

#[test]
fn pop_front_takes_the_oldest_and_empties_the_map() {
    let mut queues = queue_of(&["a", "b"]);
    assert!(
        matches!(queues.pop_front(agent()), Some(Work::Prompt { prompt, .. }) if prompt.text == "a")
    );
    assert!(
        matches!(queues.pop_front(agent()), Some(Work::Prompt { prompt, .. }) if prompt.text == "b")
    );
    assert!(queues.pop_front(agent()).is_none());
    assert!(queues.is_empty());
}
