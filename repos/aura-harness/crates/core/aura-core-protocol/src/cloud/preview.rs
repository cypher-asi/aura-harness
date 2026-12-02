//! Preview links on the mesh socket: what a node publishes
//! ([`MeshPreview`], in [`super::MeshFrame::Previews`]) and where the hub
//! opened each one ([`PreviewRoute`], in [`super::MeshFrame::PreviewRoutes`]).
//!
//! A node's link lands on a gate it runs on `gate_port`, which lets
//! through only requests carrying `token`; the hub points a named boxd
//! proxy at the gate. The token crosses only this authenticated socket and
//! never shows in `Debug` ([`PreviewToken`]).

use aura_core_types::preview::{PreviewLabel, PreviewToken};
use serde::{Deserialize, Serialize};

/// The query parameter, cookie and `X-Aura-Preview` header that carry a
/// link's token.
pub const PREVIEW_TOKEN_PARAM: &str = "aura_preview";

/// One link a node wants reachable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshPreview {
    /// Its label: the name of its boxd proxy.
    pub label: PreviewLabel,
    /// The port the agent published.
    pub port: u16,
    /// The port of the gate in front of it, where the proxy points.
    pub gate_port: u16,
    /// The agent that published it, hex.
    pub agent_id: String,
    /// What opens it.
    pub token: PreviewToken,
}

/// Where the hub opened one link: the domain of its proxy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewRoute {
    /// The link's label.
    pub label: PreviewLabel,
    /// Its proxy's HTTPS domain, without a scheme.
    pub domain: String,
}

impl PreviewRoute {
    /// The URL that opens the link: its domain, with `token`.
    #[must_use]
    pub fn url(&self, token: &PreviewToken) -> String {
        format!(
            "https://{}/?{PREVIEW_TOKEN_PARAM}={}",
            self.domain,
            token.expose()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::MeshFrame;
    use super::*;

    #[test]
    fn previews_round_trip_with_their_token_and_never_show_it() {
        let token = PreviewToken::generate();
        let frame = MeshFrame::Previews {
            links: vec![MeshPreview {
                label: PreviewLabel::parse("web").unwrap(),
                port: 5173,
                gate_port: 40123,
                agent_id: "ab".into(),
                token: token.clone(),
            }],
        };
        let text = frame.to_text();
        assert!(text.contains(token.expose()), "the wire carries it");
        assert_eq!(MeshFrame::from_text(&text).unwrap(), frame);
        assert!(!format!("{frame:?}").contains(token.expose()));
    }

    #[test]
    fn routes_round_trip_and_build_the_link() {
        let route = PreviewRoute {
            label: PreviewLabel::parse("web").unwrap(),
            domain: "web-aura-ab12.boxd.sh".into(),
        };
        let frame = MeshFrame::PreviewRoutes {
            routes: vec![route.clone()],
        };
        assert_eq!(MeshFrame::from_text(&frame.to_text()).unwrap(), frame);
        let token = PreviewToken::generate();
        assert_eq!(
            route.url(&token),
            format!(
                "https://web-aura-ab12.boxd.sh/?aura_preview={}",
                token.expose()
            )
        );
    }

    #[test]
    fn an_older_node_skips_the_frames() {
        let frame = MeshFrame::from_text(r#"{"type":"some_new_frame","x":1}"#);
        assert!(matches!(frame, Ok(MeshFrame::Unknown)), "{frame:?}");
    }
}
