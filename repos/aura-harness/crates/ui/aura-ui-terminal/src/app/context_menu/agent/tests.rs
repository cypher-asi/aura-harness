//! Which actions the agent menu offers for each state an agent may be in.

use super::{agent_actions, AgentAction as A, AgentFacts, CloudFacts};

const OWN_AWAKE: CloudFacts = CloudFacts {
    own: true,
    asleep: false,
};
const OWN_ASLEEP: CloudFacts = CloudFacts {
    own: true,
    asleep: true,
};
const FOREIGN: CloudFacts = CloudFacts {
    own: false,
    asleep: false,
};

/// A member in the channels app, not on screen, idle and local.
const IDLE: AgentFacts = AgentFacts {
    archived: false,
    busy: false,
    held: false,
    coordinator: false,
    on_screen: false,
    host_tab_here: false,
    cloud: None,
};

/// An agent on its own cloud machine, awake, otherwise as [`IDLE`].
const CLOUD: AgentFacts = AgentFacts {
    cloud: Some(OWN_AWAKE),
    ..IDLE
};

/// What the menu holds of a machine that is awake and idle, past Archive.
const MACHINE: [A; 5] = [
    A::PullChanges,
    A::SleepMachine,
    A::RunHere,
    A::ReplaceMachine,
    A::DestroyMachine,
];

fn check(cases: &[(&str, AgentFacts, Vec<A>)]) {
    for (state, facts, expected) in cases {
        assert_eq!(&agent_actions(facts), expected, "{state}");
    }
}

#[test]
fn a_local_agent_offers_stop_even_before_a_start_is_visible() {
    let held_busy = AgentFacts { busy: true, ..IDLE };
    let on_screen = AgentFacts {
        on_screen: true,
        host_tab_here: true,
        ..IDLE
    };
    check(&[
        ("idle", IDLE, vec![A::OpenChat, A::Stop, A::Archive]),
        (
            "running or starting",
            held_busy,
            vec![A::OpenChat, A::Stop, A::Archive],
        ),
        (
            "on screen: no Open chat",
            on_screen,
            vec![A::Stop, A::Archive],
        ),
    ]);
}

#[test]
fn an_own_cloud_agent_offers_its_machine_as_it_stands() {
    let asleep = AgentFacts {
        cloud: Some(OWN_ASLEEP),
        ..IDLE
    };
    let running = AgentFacts {
        busy: true,
        ..CLOUD
    };
    let wake = [
        A::PullChanges,
        A::WakeMachine,
        A::RunHere,
        A::ReplaceMachine,
        A::DestroyMachine,
    ];
    let busy = [A::PullChanges, A::SleepMachine, A::DestroyMachine];
    let idle = [A::OpenChat, A::Stop, A::Archive];
    check(&[
        ("idle awake", CLOUD, [&idle[..], &MACHINE].concat()),
        ("asleep", asleep, [&idle[..], &wake].concat()),
        (
            "running: moves and replaces only idle",
            running,
            [&[A::OpenChat, A::Stop, A::Archive][..], &busy].concat(),
        ),
    ]);
}

#[test]
fn machine_status_shows_only_on_screen_where_host_shows() {
    let host = AgentFacts {
        on_screen: true,
        host_tab_here: true,
        ..CLOUD
    };
    let in_channel = AgentFacts {
        on_screen: true,
        ..CLOUD
    };
    let status = [
        A::PullChanges,
        A::SleepMachine,
        A::MachineStatus,
        A::RunHere,
        A::ReplaceMachine,
        A::DestroyMachine,
    ];
    check(&[
        (
            "where HOST shows",
            host,
            [&[A::Stop, A::Archive][..], &status].concat(),
        ),
        (
            "in a channel",
            in_channel,
            [&[A::Stop, A::Archive][..], &MACHINE].concat(),
        ),
    ]);
}

#[test]
fn archived_foreign_and_coordinating_agents_offer_little() {
    let foreign = AgentFacts {
        busy: true,
        cloud: Some(FOREIGN),
        ..IDLE
    };
    let archived = AgentFacts {
        archived: true,
        ..IDLE
    };
    let archived_cloud = AgentFacts {
        archived: true,
        ..CLOUD
    };
    let coordinator = AgentFacts {
        coordinator: true,
        busy: true,
        ..IDLE
    };
    check(&[
        (
            "another user's cloud agent",
            foreign,
            vec![A::OpenChat, A::Stop],
        ),
        ("archived local", archived, vec![A::OpenChat, A::Unarchive]),
        (
            "archived cloud: machine gone",
            archived_cloud,
            vec![A::OpenChat, A::Unarchive],
        ),
        ("a coordinator", coordinator, vec![A::OpenChat, A::Stop]),
    ]);
}

#[test]
fn a_held_agent_offers_retry_and_an_archived_one_does_not() {
    let held = AgentFacts { held: true, ..IDLE };
    let held_cloud = AgentFacts {
        held: true,
        ..CLOUD
    };
    let held_archived = AgentFacts {
        held: true,
        archived: true,
        ..IDLE
    };
    check(&[
        (
            "held local",
            held,
            vec![A::OpenChat, A::Stop, A::Retry, A::Archive],
        ),
        (
            "held on its own machine",
            held_cloud,
            [&[A::OpenChat, A::Stop, A::Retry, A::Archive][..], &MACHINE].concat(),
        ),
        (
            "archived: nothing to retry",
            held_archived,
            vec![A::OpenChat, A::Unarchive],
        ),
    ]);
}

#[test]
fn only_stop_and_archive_ask_first_and_no_label_trails_off() {
    let all = [
        A::OpenChat,
        A::Stop,
        A::Retry,
        A::Archive,
        A::Unarchive,
        A::PullChanges,
        A::SleepMachine,
        A::WakeMachine,
        A::MachineStatus,
        A::RunHere,
        A::ReplaceMachine,
        A::DestroyMachine,
        A::RenewHubAccess,
    ];
    for action in all {
        let asks = matches!(action, A::Stop | A::Archive);
        assert_eq!(action.asks_first(), asks, "{action:?}");
        assert!(!action.label().contains('…'), "{action:?}");
    }
}

#[test]
fn only_a_coordinator_in_the_cloud_offers_to_renew_the_cloud_hubs_access() {
    let coordinator_cloud = AgentFacts {
        coordinator: true,
        ..CLOUD
    };
    let coordinator_local = AgentFacts {
        coordinator: true,
        ..IDLE
    };
    let coordinator_foreign = AgentFacts {
        coordinator: true,
        cloud: Some(FOREIGN),
        ..IDLE
    };
    check(&[
        (
            "a coordinator on its own cloud machine",
            coordinator_cloud,
            [&[A::OpenChat, A::Stop][..], &MACHINE, &[A::RenewHubAccess]].concat(),
        ),
        (
            "a coordinator here",
            coordinator_local,
            vec![A::OpenChat, A::Stop],
        ),
        (
            "another user's coordinator",
            coordinator_foreign,
            vec![A::OpenChat, A::Stop],
        ),
        (
            "a member in the cloud",
            CLOUD,
            [&[A::OpenChat, A::Stop, A::Archive][..], &MACHINE].concat(),
        ),
    ]);
}
