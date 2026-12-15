#[test]
fn the_hubs_skills_include_the_3d_agents_built_in_ones() {
    let data = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let loader = super::hub_skills(data.path(), workspace.path().to_path_buf());
    let skills = aura_context_skills::SkillManager::new(loader);
    for name in [
        "modeling-basics",
        "rig-export-unreal",
        "ue-cpp-module",
        "batch-renders",
    ] {
        assert!(skills.get(name).is_ok(), "{name} is installed");
    }
}

#[test]
fn channel_members_and_their_subagents_act_in_a_channel() {
    use aura_core_types::AgentId;
    let member = AgentId::new([1; 32]);
    let subagent = AgentId::new([2; 32]);
    let main_chat = AgentId::new([3; 32]);
    let members = std::collections::HashSet::from([member]);

    assert!(super::kernel::acts_in_channel(&members, member, &[]));
    assert!(super::kernel::acts_in_channel(
        &members,
        subagent,
        &[member]
    ));
    assert!(!super::kernel::acts_in_channel(&members, main_chat, &[]));
    assert!(!super::kernel::acts_in_channel(
        &members,
        subagent,
        &[main_chat]
    ));
}
