//! What an agent's chat says when the hub couldn't update its cloud node,
//! or its machine runs low on disk.

/// The note for a node update that failed, `why`: the old node keeps
/// running the agent's turns, without the commit tools.
pub(super) fn update_failed_note(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    format!("Couldn't update its cloud node: {why}. Tools stay off until it's updated.")
}

/// The note for a machine whose disk went low, with `free` ("6.2 GB free
/// of 98 GB"): its build files are cleaned before its next turn.
pub(super) fn low_disk_note(free: &str) -> String {
    format!(
        "Its machine is low on disk: {free}. Build files under target/ are cleaned before its \
         next turn."
    )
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

    #[test]
    fn the_low_disk_note_says_what_is_free_and_what_is_cleaned() {
        assert_eq!(
            low_disk_note("6.2 GB free of 98 GB"),
            "Its machine is low on disk: 6.2 GB free of 98 GB. Build files under target/ are \
             cleaned before its next turn."
        );
    }
}
