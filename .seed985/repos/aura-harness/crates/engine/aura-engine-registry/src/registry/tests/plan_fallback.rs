use super::*;

#[test]
fn a_plan_limit_fallback_choice_is_kept_across_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let mut registry = open(dir.path(), launch.path());
    let on = registry.create(Some("On".to_string())).unwrap().agent_id();
    let off = registry.create(Some("Off".to_string())).unwrap().agent_id();
    let never = registry
        .create(Some("Never".to_string()))
        .unwrap()
        .agent_id();

    registry
        .set_plan_limit_fallback(on, Some(PlanLimitFallback::Zos))
        .unwrap();
    registry
        .set_plan_limit_fallback(off, Some(PlanLimitFallback::Off))
        .unwrap();

    let reloaded = open(dir.path(), launch.path());
    let choice = |id| reloaded.find(id).unwrap().plan_limit_fallback();
    assert_eq!(choice(on), Some(PlanLimitFallback::Zos));
    assert_eq!(
        choice(off),
        Some(PlanLimitFallback::Off),
        "off is kept, not forgotten"
    );
    assert_eq!(choice(never), None, "no choice follows the default");
}

#[test]
fn a_cleared_choice_follows_the_default_again() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let mut registry = open(dir.path(), launch.path());
    let agent = registry.active().agent_id();
    registry
        .set_plan_limit_fallback(agent, Some(PlanLimitFallback::Zos))
        .unwrap();
    registry.set_plan_limit_fallback(agent, None).unwrap();

    let reloaded = open(dir.path(), launch.path());
    assert_eq!(reloaded.find(agent).unwrap().plan_limit_fallback(), None);
}

#[test]
fn an_unknown_agent_has_no_choice_to_keep() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let mut registry = open(dir.path(), launch.path());
    let unknown = Identity::new("0://terminal/unknown", "Unknown").agent_id;
    assert!(matches!(
        registry.set_plan_limit_fallback(unknown, Some(PlanLimitFallback::Zos)),
        Err(AgentRegistryError::NoSuchAgent { .. })
    ));
}
