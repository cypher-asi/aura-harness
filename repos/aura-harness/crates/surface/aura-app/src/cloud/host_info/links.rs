//! The LINKS section: the live preview links of the host on screen, each
//! naming the agent that published it when that is another agent.

use aura_core_types::preview::PreviewLink;
use aura_core_types::AgentId;
use aura_ui::host::HostLink;

/// The HOST tab's rows for `links`, seen from `on_screen`; `name_of`
/// names an agent by its hex id.
#[must_use]
pub fn link_rows(
    links: &[PreviewLink],
    on_screen: AgentId,
    name_of: impl Fn(&str) -> Option<String>,
) -> Vec<HostLink> {
    let mine = on_screen.to_hex();
    links
        .iter()
        .map(|link| HostLink {
            label: link.label.to_string(),
            url: link.url.clone(),
            port: link.port,
            by: (link.agent_id != mine)
                .then(|| name_of(&link.agent_id).unwrap_or_else(|| short(&link.agent_id))),
        })
        .collect()
}

/// The first eight characters of a hex id, for an agent with no name here.
fn short(hex: &str) -> String {
    hex.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_core_types::preview::PreviewLabel;

    fn link(label: &str, agent: AgentId) -> PreviewLink {
        PreviewLink {
            label: PreviewLabel::parse(label).unwrap(),
            port: 5173,
            agent_id: agent.to_hex(),
            url: "http://localhost:5173".into(),
            note: None,
        }
    }

    #[test]
    fn another_agents_link_names_it() {
        let me = AgentId::new([1; 32]);
        let other = AgentId::new([2; 32]);
        let stranger = AgentId::new([3; 32]);
        let rows = link_rows(
            &[link("web", me), link("api", other), link("docs", stranger)],
            me,
            |hex| (hex == other.to_hex()).then(|| "RUS2".to_string()),
        );
        assert_eq!(rows[0].by, None);
        assert_eq!(rows[0].url, "http://localhost:5173");
        assert_eq!(rows[1].by.as_deref(), Some("RUS2"));
        assert_eq!(rows[2].by.as_deref(), Some("03030303"));
    }
}
