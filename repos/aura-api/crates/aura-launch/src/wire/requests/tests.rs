use super::*;
use crate::wire::messages::{self, RequestField};
use crate::wire::{Code, Next};

fn start() -> StartRequest {
    StartRequest {
        protocol: crate::wire::LAUNCH_PROTOCOL,
        agent: "d".repeat(64),
        install: "desktop".into(),
        idempotency_key: "0b7e7f8e-launch-1".into(),
        node_token_hash: NodeToken::from_bytes([7; 32]).hash(),
        plan: None,
    }
}

/// The field, checked to be named by the failure the server answers with.
fn invalid_field(field: RequestField) -> &'static str {
    let failure = messages::request_invalid(field);
    assert_eq!(failure.code, Code::RequestInvalid);
    assert_eq!(failure.next, Next::UpdateApp);
    assert!(failure.message.contains(&format!("`{}`", field.as_str())));
    field.as_str()
}

#[test]
fn a_valid_start_passes() {
    assert_eq!(start().validate(), Ok(()));
}

/// A change that breaks one field, and the field it breaks.
type Breakage = (fn(&mut StartRequest), &'static str);

#[test]
fn each_invalid_start_field_is_named() {
    let table: [Breakage; 6] = [
        (|r| r.protocol = 0, "protocol"),
        (|r| r.protocol = 99, "protocol"),
        (|r| r.agent = "D".repeat(64), "agent"),
        (|r| r.agent = "d".repeat(63), "agent"),
        (|r| r.install = "has space".into(), "install"),
        (|r| r.idempotency_key = String::new(), "idempotency_key"),
    ];
    for (break_it, field) in table {
        let mut request = start();
        break_it(&mut request);
        let failure = request.validate().unwrap_err();
        assert_eq!(invalid_field(failure), field);
    }
}

#[test]
fn ready_needs_a_full_commit() {
    let ready = |commit: &str| ReadyRequest {
        protocol: 1,
        commit: commit.into(),
    };
    assert!(ready(&"a".repeat(40)).validate().is_ok());
    assert!(ready(&"a".repeat(64)).validate().is_ok());
    for bad in ["abc", &"A".repeat(40), &"g".repeat(40)] {
        let failure = ready(bad).validate().unwrap_err();
        assert_eq!(invalid_field(failure), "commit");
    }
}

#[test]
fn the_node_token_matches_only_its_hash() {
    let token = NodeToken::from_bytes([1; 32]);
    let other = NodeToken::from_bytes([2; 32]);
    let hash = token.hash();
    assert!(hash.matches(&token));
    assert!(!hash.matches(&other));
    assert_eq!(hash.to_hex(), blake3::hash(&[1; 32]).to_hex().as_str());
    assert_eq!(NodeTokenHash::parse(&hash.to_hex()), Ok(hash));
}

#[test]
fn secrets_never_show_in_debug() {
    let token = NodeToken::from_bytes([0xab; 32]);
    let advance = AdvanceRequest {
        protocol: 1,
        node_token: token.clone(),
        plan: Some(PlanAccess::Claude {
            access_token: "sk-secret-plan-token".into(),
        }),
    };
    let shown = format!("{advance:?}");
    assert!(!shown.contains(&token.reveal()), "{shown}");
    assert!(!shown.contains("sk-secret"), "{shown}");
    assert!(shown.contains("Claude"));
}

#[test]
fn token_text_must_be_64_lowercase_hex() {
    for bad in ["", "abc", &"A".repeat(64), &"g".repeat(64), &"a".repeat(65)] {
        let json = serde_json::to_string(bad).unwrap();
        assert!(serde_json::from_str::<NodeToken>(&json).is_err(), "{bad}");
        assert!(
            serde_json::from_str::<NodeTokenHash>(&json).is_err(),
            "{bad}"
        );
    }
    let token: NodeToken = serde_json::from_str(&format!("\"{}\"", "0f".repeat(32))).unwrap();
    assert_eq!(token, NodeToken::from_bytes([0x0f; 32]));
}

#[test]
fn capabilities_answer_this_protocol() {
    let json = serde_json::to_value(Capabilities::current()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"launch_protocol": 1, "claim": true})
    );
    // An API from before the claim route says nothing of it.
    let older: Capabilities = serde_json::from_str(r#"{"launch_protocol":1}"#).unwrap();
    assert!(!older.claim);
}

#[test]
fn a_claim_names_an_agent_and_a_supported_protocol() {
    let claim = |protocol, agent: &str| super::ClaimRequest {
        protocol,
        agent: agent.into(),
        expected_generation: None,
        node_token: NodeToken::from_bytes([9; 32]),
    };
    assert_eq!(claim(1, &"a".repeat(64)).validate(), Ok(()));
    assert_eq!(
        claim(99, &"a".repeat(64)).validate(),
        Err(RequestField::Protocol)
    );
    for agent in ["", "abc", &"A".repeat(64), &"g".repeat(64)] {
        assert_eq!(claim(1, agent).validate(), Err(RequestField::Agent));
    }
    assert!(!format!("{:?}", claim(1, "a")).contains("0909"));
}

#[test]
fn a_claim_can_pin_its_generation_without_breaking_older_requests() {
    let old = serde_json::json!({"agent":"a".repeat(64),"protocol":1,"node_token":"0a".repeat(32)});
    let mut claim: ClaimRequest = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(claim.expected_generation, None);
    assert_eq!(serde_json::to_value(&claim).unwrap(), old);
    claim.expected_generation = Some("bd".repeat(32));
    assert_eq!(claim.validate(), Ok(()));
    for bad in ["", "short", &"A".repeat(64), &"z".repeat(64)] {
        claim.expected_generation = Some(bad.to_owned());
        assert_eq!(
            invalid_field(claim.validate().unwrap_err()),
            "expected_generation"
        );
    }
}
