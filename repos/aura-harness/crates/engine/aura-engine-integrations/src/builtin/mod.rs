//! The integrations aura ships with: [`GitHub`], [`Boxd`], [`Runpod`]
//! and [`RenderNetwork`].
//!
//! GitHub and boxd only describe and check what aura already uses; how
//! they work today (the `gh` CLI or `GH_TOKEN` for the REPO tab, the
//! GitHub App for cloud pushes, `BOXD_API_KEY` from `.env` for cloud
//! machines) is unchanged. They add a status, a Test, and a sealed place
//! for a token or key entered in the Integrations panel.

mod boxd;
mod github;
mod hosting;
mod render_network;
mod runpod;

pub use self::boxd::Boxd;
pub use self::github::{GitHub, COMMIT_CREDIT};
pub use self::render_network::RenderNetwork;
pub use self::runpod::Runpod;

use crate::integration::Integration;
use aura_exec_tools::render_network::transfer::Transfers;
use std::path::PathBuf;
use std::sync::Arc;

/// What the built-in integrations need to know about this hub.
#[derive(Debug, Clone, Default)]
pub struct BuiltinOptions {
    /// Whether the hub has a GitHub App configured for cloud pushes
    /// (`AURA_GITHUB_APP_*`)
    pub github_app: bool,
    /// The integrations folder, for files an integration keeps besides
    /// its credential (Render Network's spend ledger). `None` keeps them
    /// in memory.
    pub dir: Option<PathBuf>,
    /// Where Render Network runs its transfers, when the app keeps them
    /// (to tell agents when one ends); else Render Network keeps its own.
    pub render_transfers: Option<Arc<Transfers>>,
}

/// Every built-in integration, in the panel's order.
#[must_use]
pub fn builtin(options: BuiltinOptions) -> Vec<Arc<dyn Integration>> {
    vec![
        Arc::new(GitHub::new(options.github_app)),
        Arc::new(Boxd::new()),
        Arc::new(Runpod::new()),
        Arc::new(render_network(options.dir, options.render_transfers)),
        Arc::new(hosting::Hosting::render()),
        Arc::new(hosting::Hosting::vercel()),
        Arc::new(hosting::Hosting::heroku()),
    ]
}

fn render_network(dir: Option<PathBuf>, transfers: Option<Arc<Transfers>>) -> RenderNetwork {
    let ledger = dir.map(|dir| dir.join(aura_exec_tools::render_network::LEDGER_FILE));
    let render = RenderNetwork::new(ledger);
    match transfers {
        Some(transfers) => render.with_transfers(transfers),
        None => render,
    }
}

/// `d***@example.com`: enough to recognize an account by.
pub(crate) fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((user, domain)) => {
            let first: String = user.chars().take(1).collect();
            format!("{first}***@{domain}")
        }
        None => "***".to_string(),
    }
}
