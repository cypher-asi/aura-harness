//! The programmed agents in the roster: after the LLM agents, with
//! abbreviations from the same registry, and their names reserved.

use super::*;

#[test]
fn programmed_agents_follow_the_llm_agents_with_registry_abbreviations() {
    let fixture = fixture("unused");
    let summaries = fixture.hub.definition_summaries();
    let programmed: Vec<&AgentDefinitionSummary> = summaries
        .iter()
        .filter(|summary| summary.programmed.is_some())
        .collect();
    let names: Vec<&str> = programmed.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["merge-leader", "merge-runner", "supervisor"]);
    let first = summaries
        .iter()
        .position(|summary| summary.programmed.is_some())
        .unwrap();
    assert!(
        summaries[first..].iter().all(|s| s.programmed.is_some()),
        "programmed agents come last"
    );
    assert_eq!(programmed[0].abbreviation.as_deref(), Some("MLE"));
    assert_eq!(programmed[1].abbreviation.as_deref(), Some("MRU"));
    assert_eq!(programmed[2].abbreviation.as_deref(), Some("SUP"));
    // Reserved: asked again, the registry gives the same letters.
    let again = lock(&fixture.hub.registry)
        .reserve_prefixes(&["merge-leader", "merge-runner", "supervisor"])
        .unwrap();
    assert_eq!(again, ["MLE", "MRU", "SUP"]);
    let mut abbreviations: Vec<&str> = summaries
        .iter()
        .filter_map(|s| s.abbreviation.as_deref())
        .collect();
    let all = abbreviations.len();
    abbreviations.sort_unstable();
    abbreviations.dedup();
    assert_eq!(abbreviations.len(), all, "no two definitions share letters");
}

#[test]
fn a_user_definition_with_a_programmed_agents_name_is_left_out() {
    let fixture = fixture("unused");
    let file = fixture
        ._data
        .path()
        .join("agent_defs")
        .join("supervisor.md");
    std::fs::write(
        &file,
        "---\nname: supervisor\ndescription: \"An LLM supervisor\"\n---\nWatch things.\n",
    )
    .unwrap();
    fixture.hub.reload_definitions();
    let summaries = fixture.hub.definition_summaries();
    let supervisors: Vec<&AgentDefinitionSummary> = summaries
        .iter()
        .filter(|summary| summary.name == "supervisor")
        .collect();
    assert_eq!(supervisors.len(), 1, "{summaries:?}");
    assert!(supervisors[0].programmed.is_some());
}
