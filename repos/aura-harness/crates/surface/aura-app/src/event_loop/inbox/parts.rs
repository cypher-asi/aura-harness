//! One turn's answer to several senders, split so each gets its own part.
//!
//! A member's folded turn can answer requests from more than one sender
//! ([`crate::event_loop::gather`]). It is asked to answer each on lines
//! that start with the sender's code (`RUS2: …`); each sender then gets
//! those lines alone, and a sender whose code starts no line gets the
//! whole answer, as with a single sender.

use super::*;

/// The codes of the senders of `answered`, when there is more than one;
/// empty for one, who gets the whole answer.
pub(super) fn sender_codes<T>(hub: &AgentHub, answered: &[(Owed, T)]) -> Vec<(AgentId, String)> {
    let mut senders: Vec<AgentId> = Vec::new();
    for (owed, _) in answered {
        if !senders.contains(&owed.from) {
            senders.push(owed.from);
        }
    }
    if senders.len() < 2 {
        return Vec::new();
    }
    let registry = lock(&hub.registry);
    senders
        .into_iter()
        .filter_map(|id| Some((id, Named::of(registry.find(id)?).short().to_string())))
        .collect()
}

/// The part of `said` for sender `from` among `codes`: from a line that
/// starts with its code up to one that starts with another's, the code
/// left out. `None` when no line starts with its code.
pub(super) fn part_for(said: &str, from: AgentId, codes: &[(AgentId, String)]) -> Option<String> {
    let mine = &codes.iter().find(|(id, _)| *id == from)?.1;
    let mut part = Vec::new();
    let mut inside = false;
    for line in said.lines() {
        match addressed(line, codes) {
            Some((code, rest)) => {
                inside = code == mine;
                if inside {
                    part.push(rest);
                }
            }
            None if inside => part.push(line),
            None => {}
        }
    }
    let part = part.join("\n").trim().to_string();
    (!part.is_empty()).then_some(part)
}

/// The code among `codes` that `line` starts with, past list, quote,
/// heading and bold marks (`- **RUS2:** …`), with the rest of the line.
fn addressed<'l, 'c>(line: &'l str, codes: &'c [(AgentId, String)]) -> Option<(&'c str, &'l str)> {
    let bare = line.trim_start_matches(|c: char| c.is_whitespace() || "-*#>".contains(c));
    codes.iter().find_map(|(_, code)| {
        let rest = bare.strip_prefix(code.as_str())?;
        let rest = rest.strip_prefix("**").unwrap_or(rest);
        let rest = rest.strip_prefix(':')?;
        let rest = rest.strip_prefix("**").unwrap_or(rest);
        Some((code.as_str(), rest.trim_start()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes() -> Vec<(AgentId, String)> {
        vec![
            (AgentId::new([2; 32]), "RUS2".to_string()),
            (AgentId::new([21; 32]), "RUS21".to_string()),
            (AgentId::new([1; 32]), "COO1".to_string()),
        ]
    }

    #[test]
    fn each_sender_gets_the_lines_addressed_to_it() {
        let said =
            "Handled the backlog.\n\nRUS2: The header uses the old tokens.\nI left a note.\n\
                    - **COO1:** Shipped as q4.\nRUS21: No, src/y.rs is yours.";
        let codes = codes();
        let part = |id: u8| part_for(said, AgentId::new([id; 32]), &codes);
        assert_eq!(
            part(2).as_deref(),
            Some("The header uses the old tokens.\nI left a note.")
        );
        assert_eq!(part(1).as_deref(), Some("Shipped as q4."));
        assert_eq!(part(21).as_deref(), Some("No, src/y.rs is yours."));
    }

    #[test]
    fn a_sender_nobody_addressed_has_no_part() {
        let codes = codes();
        let said = "All done; see the PR.";
        assert_eq!(part_for(said, AgentId::new([2; 32]), &codes), None);
        let unknown = AgentId::new([9; 32]);
        assert_eq!(part_for("RUS2: yes", unknown, &codes), None);
    }

    #[test]
    fn bold_codes_and_headings_count() {
        let codes = codes();
        let said = "## RUS2: Header\nFixed.\n**COO1**: Queued.";
        let rus2 = part_for(said, AgentId::new([2; 32]), &codes);
        assert_eq!(rus2.as_deref(), Some("Header\nFixed."));
        let coo1 = part_for(said, AgentId::new([1; 32]), &codes);
        assert_eq!(coo1.as_deref(), Some("Queued."));
    }
}
