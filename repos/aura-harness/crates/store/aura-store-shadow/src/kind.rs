//! The `kind` column of a record row: the entry's transaction type as a
//! small number, so Postgres can filter on it without opening the body.

use aura_core_types::TransactionType;

/// `tx_type`'s code. The match is exhaustive, so a new transaction type
/// can't be added without a code; codes are never reused.
pub(crate) const fn code(tx_type: TransactionType) -> i16 {
    match tx_type {
        TransactionType::UserPrompt => 1,
        TransactionType::AgentMsg => 2,
        TransactionType::Trigger => 3,
        TransactionType::ActionResult => 4,
        TransactionType::System => 5,
        TransactionType::SessionStart => 6,
        TransactionType::ToolProposal => 7,
        TransactionType::ToolExecution => 8,
        TransactionType::PolicyDecision => 9,
        TransactionType::ProcessComplete => 10,
        TransactionType::Reasoning => 11,
        TransactionType::SubagentSpawn => 12,
        TransactionType::Outcome => 13,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_type_has_its_own_code() {
        let all = [
            TransactionType::UserPrompt,
            TransactionType::AgentMsg,
            TransactionType::Trigger,
            TransactionType::ActionResult,
            TransactionType::System,
            TransactionType::SessionStart,
            TransactionType::ToolProposal,
            TransactionType::ToolExecution,
            TransactionType::PolicyDecision,
            TransactionType::ProcessComplete,
            TransactionType::Reasoning,
            TransactionType::SubagentSpawn,
            TransactionType::Outcome,
        ];
        let codes: HashSet<i16> = all.into_iter().map(code).collect();
        assert_eq!(codes.len(), all.len());
        assert!(!codes.contains(&0), "0 is left for unknown");
    }
}
