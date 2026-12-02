//! Preview links of placed agents' machines: the hub opens a named boxd
//! proxy for each link a node publishes ([`MeshFrame::Previews`]),
//! answers with where it opened them ([`MeshFrame::PreviewRoutes`]) and
//! keeps the live links for the HOST tab.
//!
//! ## Invariants
//!
//! - A machine's named proxies are exactly the links its node last
//!   asked for: a reconcile closes the others and opens or moves the
//!   wanted ones, each to the link's gate, never to its app's port.
//! - Reconciles of one machine run one at a time; hints that arrive
//!   meanwhile fold into one more run.
//! - No link is shown for a machine that is asleep, gone, or whose socket
//!   closed: [`CloudHub::previews_of`] reads only awake machines, and the
//!   links are forgotten when the socket ends (a wake resends them).
//! - A link's URL carries its token, so URLs are never logged.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use aura_core_protocol::cloud::{MeshFrame, MeshPreview, PreviewRoute};
use aura_core_types::preview::{PreviewLabel, PreviewLink};

use super::CloudHub;
use crate::{NamedProxy, VmProvider};

/// One machine's links: what its node wants and what is live.
#[derive(Default)]
pub(super) struct MachinePreviews {
    /// The node's last set, by label.
    wanted: BTreeMap<PreviewLabel, MeshPreview>,
    /// The links opened, by label.
    live: BTreeMap<PreviewLabel, PreviewLink>,
    /// A reconcile runs.
    running: bool,
    /// Another frame came while it ran.
    dirty: bool,
}

impl CloudHub {
    /// Take `hex`'s node's links, reconciling its proxies in the
    /// background.
    pub(super) fn note_previews(self: &Arc<Self>, hex: &str, links: Vec<MeshPreview>) {
        let start = {
            let mut all = self.previews.lock();
            let machine = all.entry(hex.to_string()).or_default();
            machine.wanted = links
                .into_iter()
                .map(|link| (link.label.clone(), link))
                .collect();
            machine.dirty = true;
            !std::mem::replace(&mut machine.running, true)
        };
        if start {
            let hub = Arc::clone(self);
            let hex = hex.to_string();
            tokio::spawn(async move { hub.reconcile_previews(&hex).await });
        }
    }

    /// Reconcile `hex`'s proxies until no frame came while it ran.
    async fn reconcile_previews(self: Arc<Self>, hex: &str) {
        loop {
            let wanted = {
                let mut all = self.previews.lock();
                let Some(machine) = all.get_mut(hex) else {
                    return;
                };
                if !machine.dirty {
                    machine.running = false;
                    return;
                }
                machine.dirty = false;
                machine.wanted.clone()
            };
            let live = self.reconcile_once(hex, &wanted).await;
            let routes: Vec<PreviewRoute> = live
                .iter()
                .map(|(label, (route, _))| PreviewRoute {
                    label: label.clone(),
                    domain: route.domain.clone(),
                })
                .collect();
            if let Some(link) = self.links.lock().get(hex) {
                let _ = link.frames.send(MeshFrame::PreviewRoutes { routes });
            }
            if let Some(machine) = self.previews.lock().get_mut(hex) {
                machine.live = live
                    .into_iter()
                    .map(|(label, (_, link))| (label, link))
                    .collect();
            }
        }
    }

    /// One pass over `hex`'s machine: close the proxies not wanted, open
    /// or move the wanted ones; the links opened.
    async fn reconcile_once(
        &self,
        hex: &str,
        wanted: &BTreeMap<PreviewLabel, MeshPreview>,
    ) -> BTreeMap<PreviewLabel, (PreviewRoute, PreviewLink)> {
        let mut live = BTreeMap::new();
        let Some(machine) = self.fleet.view(hex).map(|view| view.machine.name) else {
            return live;
        };
        let provider = self.fleet.provider();
        let existing: HashMap<String, NamedProxy> = match provider.named_proxies(&machine).await {
            Ok(proxies) => proxies.into_iter().map(|p| (p.name.clone(), p)).collect(),
            Err(err) => {
                tracing::warn!(%machine, error = %err, "couldn't list the machine's preview proxies; the next frame tries again");
                return live;
            }
        };
        close_unwanted(provider.as_ref(), &machine, &existing, wanted).await;
        for (label, link) in wanted {
            let domain = match existing.get(label.as_str()) {
                Some(proxy) if proxy.port == link.gate_port && !proxy.domain.is_empty() => {
                    Ok(proxy.domain.clone())
                }
                _ => {
                    provider
                        .open_proxy(&machine, label.as_str(), link.gate_port)
                        .await
                }
            };
            match domain {
                Ok(domain) => {
                    tracing::info!(%machine, %label, port = link.port, "opened a preview link");
                    live.insert(label.clone(), opened(link, domain));
                }
                Err(err) => {
                    tracing::warn!(%machine, %label, error = %err, "couldn't open a preview proxy; the next frame tries again");
                }
            }
        }
        live
    }

    /// The live preview links of `hex`'s machine; none while it sleeps or
    /// once it is gone.
    #[must_use]
    pub fn previews_of(&self, hex: &str) -> Vec<PreviewLink> {
        let awake = self
            .fleet
            .view(hex)
            .is_some_and(|view| !view.state.is_asleep());
        if !awake {
            return Vec::new();
        }
        self.previews
            .lock()
            .get(hex)
            .map(|machine| machine.live.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Forget `hex`'s links once its socket is gone: its machine sleeps,
    /// was recalled or destroyed. A wake's first frame brings them back.
    pub(super) fn forget_previews(&self, hex: &str) {
        let mut all = self.previews.lock();
        if let Some(machine) = all.get_mut(hex) {
            machine.wanted.clear();
            machine.live.clear();
            if !machine.running {
                all.remove(hex);
            }
        }
    }
}

/// Close `machine`'s proxies of `existing` that no link of `wanted` names.
async fn close_unwanted(
    provider: &dyn VmProvider,
    machine: &str,
    existing: &HashMap<String, NamedProxy>,
    wanted: &BTreeMap<PreviewLabel, MeshPreview>,
) {
    for name in existing.keys() {
        let kept = PreviewLabel::parse(name).is_ok_and(|label| wanted.contains_key(&label));
        if kept {
            continue;
        }
        if let Err(err) = provider.close_proxy(machine, name).await {
            tracing::warn!(%machine, label = %name, error = %err, "couldn't close a preview proxy");
        }
    }
}

/// The route and live link of `link`, opened at `domain`.
fn opened(link: &MeshPreview, domain: String) -> (PreviewRoute, PreviewLink) {
    let route = PreviewRoute {
        label: link.label.clone(),
        domain,
    };
    let shown = PreviewLink {
        label: link.label.clone(),
        port: link.port,
        agent_id: link.agent_id.clone(),
        url: route.url(&link.token),
        note: None,
    };
    (route, shown)
}
