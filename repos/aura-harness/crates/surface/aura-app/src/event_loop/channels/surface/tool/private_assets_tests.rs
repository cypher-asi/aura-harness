use super::*;
use crate::event_loop::channels::{add_agent, create_channel};
use crate::event_loop::subagents::tests::fixture;
use aura_core_protocol::cloud::MAX_CALL_RESULT_BYTES;
use aura_store_db::NewChannel;

#[test]
fn no_caller_or_destination_override() {
    let tool = private_assets_tool();
    assert!(!tool.read_only);
    assert_eq!(tool.input_schema["additionalProperties"], false);
    for args in [
        json!({"action":"stage", "target":"a", "paths":["clip"], "caller":"b"}),
        json!({"action":"inspect", "bundle_id":"id", "agent":"b"}),
        json!({"action":"restore", "bundle_id":"id", "target":"b"}),
        json!({"action":"restore", "bundle_id":"id", "paths":["elsewhere"]}),
        json!({"action":"stage", "paths":["clip"]}),
    ] {
        assert!(serde_json::from_value::<AssetAction>(args).is_err());
    }
}

#[tokio::test]
async fn only_another_reachable_channel_member_by_id() {
    let fixture = fixture("unused");
    let hub = &fixture.hub;
    let channel = |slug: &str| NewChannel {
        slug: slug.into(),
        title: slug.into(),
        ..NewChannel::default()
    };
    let first = create_channel(hub, channel("site")).await.unwrap();
    let second = create_channel(hub, channel("other")).await.unwrap();
    let join = |boss| add_agent(hub, boss, "reviewer").unwrap().agent_id();
    let caller = join(first.coordinator);
    let peer = join(first.coordinator);
    let outsider = join(second.coordinator);
    assert_eq!(recipient(hub, caller, &peer.to_hex()).await.unwrap(), peer);
    for id in [caller, first.coordinator, outsider] {
        assert!(recipient(hub, caller, &id.to_hex()).await.is_err());
    }
    assert!(recipient(hub, caller, "reviewer").await.is_err());
}

#[test]
fn even_maximally_escaped_manifest_fits_the_mesh() {
    let files = vec![
        json!({
            "path": "\u{0001}".repeat(96), "size": u64::MAX, "sha256": "a".repeat(64)
        });
        128
    ];
    let result = json!({
        "status":"inspect", "bundle_id":"b".repeat(64), "destination_verified":false,
        "staged_manifest":{"sender":"c".repeat(64), "recipient":"d".repeat(64), "files":files}
    });
    assert!(serde_json::to_vec(&result).unwrap().len() <= MAX_CALL_RESULT_BYTES);
}
