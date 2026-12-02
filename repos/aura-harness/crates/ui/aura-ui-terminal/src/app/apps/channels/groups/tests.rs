use super::*;

fn groups(names: &[&str]) -> ChannelGroups {
    let mut groups = ChannelGroups::default();
    for name in names {
        groups.add(name).expect("a fresh name");
    }
    groups
}

fn names(groups: &ChannelGroups) -> Vec<&str> {
    groups.as_slice().iter().map(|g| g.name.as_str()).collect()
}

#[test]
fn groups_are_added_last_with_fresh_ids() {
    let mut groups = groups(&["companies", "personal"]);
    assert_eq!(names(&groups), ["companies", "personal"]);
    assert!(groups.remove("g1"));
    let id = groups.add("work").expect("a fresh name");
    assert_eq!(id, "g3", "ids are one past the highest, never reused");
    assert_eq!(names(&groups), ["personal", "work"]);
}

#[test]
fn a_name_is_trimmed_cut_and_never_empty() {
    let mut groups = ChannelGroups::default();
    assert_eq!(groups.add("   "), Err(GroupNameError::Empty));
    let id = groups.add(&format!("  {}  ", "x".repeat(80))).expect("cut");
    assert_eq!(groups.get(&id).map(|g| g.name.chars().count()), Some(48));
}

#[test]
fn no_two_groups_share_a_name_ignoring_case() {
    let mut groups = groups(&["Personal", "work"]);
    assert_eq!(
        groups.add("personal"),
        Err(GroupNameError::Taken("Personal".into()))
    );
    assert_eq!(
        groups.rename("g2", "PERSONAL"),
        Err(GroupNameError::Taken("Personal".into()))
    );
    assert_eq!(groups.rename("g1", "personal"), Ok(()), "its own name");
    assert_eq!(names(&groups), ["personal", "work"]);
}

#[test]
fn renaming_keeps_the_id_and_the_channels() {
    let mut groups = groups(&["companies"]);
    groups.move_channel("c1", Some("g1"));
    assert_eq!(groups.rename("g1", "  clients "), Ok(()));
    let group = groups.get("g1").expect("still there");
    assert_eq!(group.name, "clients");
    assert_eq!(group.channels, ["c1"]);
    assert_eq!(groups.rename("g9", "x"), Err(GroupNameError::Unknown));
    assert_eq!(groups.rename("g1", ""), Err(GroupNameError::Empty));
}

#[test]
fn removing_a_group_leaves_its_channels_ungrouped() {
    let mut groups = groups(&["companies", "personal"]);
    groups.move_channel("c1", Some("g1"));
    groups.move_channel("c2", Some("g2"));
    assert!(groups.remove("g1"));
    assert_eq!(groups.group_of("c1"), None);
    assert_eq!(groups.group_of("c2"), Some("g2"));
    assert!(!groups.remove("g1"), "already gone");
}

#[test]
fn a_channel_moves_into_between_and_out_of_groups() {
    let mut groups = groups(&["companies", "personal"]);
    assert!(groups.move_channel("c1", Some("g1")));
    assert!(groups.move_channel("c2", Some("g1")));
    assert_eq!(
        groups.get("g1").map(|g| g.channels.clone()),
        Some(vec!["c1".into(), "c2".into()])
    );
    assert!(groups.move_channel("c1", Some("g2")));
    assert_eq!(groups.group_of("c1"), Some("g2"));
    assert_eq!(
        groups.get("g1").map(|g| g.channels.clone()),
        Some(vec!["c2".into()])
    );
    assert!(!groups.move_channel("c1", Some("g2")), "already there");
    assert!(!groups.move_channel("c1", Some("g9")), "no such group");
    assert!(groups.move_channel("c1", None));
    assert_eq!(groups.group_of("c1"), None);
    assert!(!groups.move_channel("c1", None));
}

#[test]
fn a_new_group_is_called_new_group_then_numbered() {
    let mut groups = ChannelGroups::default();
    assert_eq!(groups.default_name(), "New group");
    groups.add(&groups.default_name()).expect("fresh");
    assert_eq!(groups.default_name(), "New group 2");
    groups.add("new group 3").expect("fresh");
    assert_eq!(groups.default_name(), "New group 2");
}

#[test]
fn folding_flips_the_group_only() {
    let mut groups = groups(&["a", "b"]);
    groups.toggle_fold("g1");
    assert_eq!(groups.get("g1").map(|g| g.folded), Some(true));
    assert_eq!(groups.get("g2").map(|g| g.folded), Some(false));
    groups.toggle_fold("g1");
    assert_eq!(groups.get("g1").map(|g| g.folded), Some(false));
}

#[test]
fn there_are_at_most_sixty_four_groups() {
    let mut groups = ChannelGroups::default();
    for n in 0..MAX_GROUPS {
        groups.add(&format!("group {n}")).expect("room left");
    }
    assert_eq!(groups.add("one more"), Err(GroupNameError::TooMany));
}
