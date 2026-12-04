//! The programmed agents' definitions in the roster: after the LLM
//! agents', their abbreviations reserved in the same registry so no
//! other definition can take them.

use aura_ui::events::{AgentDefinitionSummary, ProgrammedAgent};

/// The names to reserve abbreviations for after the LLM definitions', in
/// roster order.
pub(crate) fn names() -> [&'static str; ProgrammedAgent::ALL.len()] {
    ProgrammedAgent::ALL.map(ProgrammedAgent::name)
}

/// Whether a user's definition named `name` is left out of the roster:
/// the name is a programmed agent's.
pub(crate) fn is_reserved(name: &str) -> bool {
    ProgrammedAgent::named(name).is_some()
}

/// The programmed agents' roster rows, given their `abbreviations` in
/// [`ProgrammedAgent::ALL`] order; one without falls back to its
/// preferred letters.
pub(crate) fn summaries(abbreviations: &[String]) -> Vec<AgentDefinitionSummary> {
    ProgrammedAgent::ALL
        .into_iter()
        .enumerate()
        .map(|(at, agent)| AgentDefinitionSummary {
            name: agent.name().to_string(),
            description: agent.description().to_string(),
            abbreviation: Some(
                abbreviations
                    .get(at)
                    .cloned()
                    .unwrap_or_else(|| agent.preferred_abbreviation().to_string()),
            ),
            programmed: Some(agent),
        })
        .collect()
}
