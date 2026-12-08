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
