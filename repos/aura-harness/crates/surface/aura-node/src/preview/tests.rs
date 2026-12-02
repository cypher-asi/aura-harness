use std::collections::HashSet;

use super::*;

const AGENT: AgentId = AgentId::new([7; 32]);

#[derive(Default)]
struct Ports(parking_lot::Mutex<HashSet<u16>>);

#[async_trait]
impl PortProbe for Ports {
    async fn answers(&self, port: u16) -> bool {
        self.0.lock().contains(&port)
    }
}

fn previews(ports: &Arc<Ports>, wait: Duration) -> Arc<NodePreviews> {
    NodePreviews::with(ports.clone(), IpAddr::V4(Ipv4Addr::LOCALHOST), wait)
}

fn label(raw: &str) -> PreviewLabel {
    PreviewLabel::parse(raw).unwrap()
}

#[tokio::test]
async fn a_publish_waits_for_the_hub_and_returns_the_tokened_link() {
    let ports = Arc::new(Ports::default());
    ports.0.lock().insert(5173);
    let previews = previews(&ports, Duration::from_secs(20));
    let mut wanted = previews.subscribe();
    let hub = Arc::clone(&previews);
    tokio::spawn(async move {
        wanted.changed().await.unwrap();
        let routes = hub
            .wanted()
            .into_iter()
            .map(|link| PreviewRoute {
                label: link.label,
                domain: "web-aura-ab.boxd.sh".into(),
            })
            .collect();
        hub.set_routes(routes);
    });
    let link = previews.publish(AGENT, label("web"), 5173).await.unwrap();
    let token = previews.wanted()[0].token.clone();
    assert_eq!(
        link.url,
        format!(
            "https://web-aura-ab.boxd.sh/?aura_preview={}",
            token.expose()
        )
    );
    assert_eq!(link.note, None);
    assert_eq!(previews.list(AGENT), vec![link]);
}

#[tokio::test]
async fn a_link_the_hub_never_opened_says_so_and_unpublishing_takes_it_off() {
    let ports = Arc::new(Ports::default());
    ports.0.lock().insert(3000);
    let previews = previews(&ports, Duration::from_millis(10));
    let link = previews.publish(AGENT, label("api"), 3000).await.unwrap();
    assert_eq!(link.url, PENDING_URL);
    assert_eq!(link.note.as_deref(), Some(PENDING_NOTE));
    let wanted = previews.wanted();
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].port, 3000);
    assert_ne!(wanted[0].gate_port, 3000, "the proxy points at the gate");
    assert!(
        previews
            .publish(AGENT, label("gate"), wanted[0].gate_port)
            .await
            .is_err(),
        "a gate's port can't be published"
    );
    let version = *previews.subscribe().borrow();
    previews.unpublish(AGENT, &label("api")).await.unwrap();
    assert!(*previews.subscribe().borrow() > version, "the hub is told");
    assert!(previews.wanted().is_empty());
    assert!(previews.list(AGENT).is_empty());
}

#[tokio::test]
async fn a_port_nothing_answers_on_is_refused_and_a_closed_one_dropped() {
    let ports = Arc::new(Ports::default());
    let previews = previews(&ports, Duration::from_millis(10));
    let refused = previews.publish(AGENT, label("web"), 5173).await;
    assert!(refused.unwrap_err().contains("nothing answers"));
    ports.0.lock().insert(5173);
    previews.publish(AGENT, label("web"), 5173).await.unwrap();
    previews.set_routes(vec![PreviewRoute {
        label: label("web"),
        domain: "web-aura-ab.boxd.sh".into(),
    }]);
    ports.0.lock().clear();
    for _ in 1..aura_exec_tools::preview::MISSES_TO_DROP {
        assert!(previews.sweep().await.is_empty());
    }
    assert_eq!(previews.sweep().await.len(), 1);
    assert!(previews.wanted().is_empty());
    assert!(
        previews.inner.lock().routes.is_empty(),
        "its route goes too"
    );
}
