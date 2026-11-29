//! What an agent's chat says when the hub couldn't update its cloud node.

/// The note for a node update that failed, `why`: the old node keeps
/// running the agent's turns, without the commit tools.
pub(super) fn update_failed_note(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    format!("Couldn't update its cloud node: {why}. Tools stay off until it's updated.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_names_why_and_that_tools_stay_off() {
        let note = update_failed_note("the update failed: disk full.");
        assert_eq!(
            note,
            "Couldn't update its cloud node: the update failed: disk full. Tools stay off until it's updated."
        );
    }
}
