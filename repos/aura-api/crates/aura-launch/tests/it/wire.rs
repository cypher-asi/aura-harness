//! The golden wire fixtures: every file parses into its type and holds
//! exactly the value the typed wire builds. Set `AURA_LAUNCH_BLESS=1` to
//! rewrite them after a deliberate wire change.

use aura_launch::fixtures;
use aura_launch::wire::{
    AdvanceRequest, Capabilities, ClaimRequest, CleanupState, Code, EnrollRequest, ErrorBody,
    LaunchView, Next, Phase, ReadyRequest, StartRequest,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::Path;

fn blessing() -> bool {
    std::env::var_os("AURA_LAUNCH_BLESS").is_some_and(|value| value == "1")
}

/// Compare the file at `path` with `expected`, or write it when blessing.
fn check(path: &str, expected: &Value) {
    let file = fixtures::dir().join(path);
    if blessing() {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let text = serde_json::to_string_pretty(expected).unwrap() + "\n";
        std::fs::write(&file, text).unwrap();
        return;
    }
    let text = std::fs::read_to_string(&file).unwrap_or_else(|error| {
        panic!(
            "{}: {error}; bless with AURA_LAUNCH_BLESS=1",
            file.display()
        )
    });
    let found: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(&found, expected, "{path} differs from the typed wire");
}

fn parse<T: DeserializeOwned>(path: &str) -> T {
    let text = std::fs::read_to_string(fixtures::dir().join(path)).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// Parse into `T`, serialize again, and get the same JSON.
fn round_trips<T: DeserializeOwned + serde::Serialize>(path: &str) {
    let text = std::fs::read_to_string(fixtures::dir().join(path)).unwrap();
    let value: T = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"));
    let again = serde_json::to_value(&value).unwrap();
    assert_eq!(
        again,
        serde_json::from_str::<Value>(&text).unwrap(),
        "{path}"
    );
}

#[test]
fn request_and_response_fixtures_hold_the_typed_wire() {
    for (path, expected) in fixtures::messages().unwrap() {
        check(path, &expected);
    }
    round_trips::<StartRequest>("requests/start.json");
    round_trips::<StartRequest>("requests/start_with_plan.json");
    round_trips::<AdvanceRequest>("requests/advance.json");
    round_trips::<ReadyRequest>("requests/ready.json");
    round_trips::<EnrollRequest>("requests/enroll.json");
    round_trips::<ClaimRequest>("requests/claim.json");
    round_trips::<Capabilities>("responses/capabilities.json");
    round_trips::<LaunchView>("responses/launch_pending.json");
    round_trips::<LaunchView>("responses/launch_ready_server.json");
    round_trips::<LaunchView>("responses/launch_failed.json");
}

#[test]
fn every_code_has_a_failure_fixture() {
    let samples = fixtures::failures();
    for code in Code::ALL {
        let sample = samples
            .iter()
            .find(|failure| &failure.code == code)
            .unwrap();
        let path = format!("failures/{code}.json");
        let body = ErrorBody {
            error: sample.clone(),
        };
        check(&path, &serde_json::to_value(&body).unwrap());
        assert_eq!(parse::<ErrorBody>(&path), body, "{path}");
    }
    assert_eq!(samples.len(), Code::ALL.len());
}

#[test]
fn no_failure_fixture_is_left_over() {
    let dir = fixtures::dir().join("failures");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let code = Path::new(&name).file_stem().unwrap().to_str().unwrap();
        assert!(
            Code::parse(code).is_known(),
            "failures/{name} names no code"
        );
    }
}

#[test]
fn the_start_fixture_is_valid_and_matches_its_token() {
    let start: StartRequest = parse("requests/start.json");
    assert_eq!(start.validate(), Ok(()));
    let advance: AdvanceRequest = parse("requests/advance.json");
    assert!(start.node_token_hash.matches(&advance.node_token));
}

#[test]
fn an_unknown_code_still_shows_the_server_message() {
    let body: ErrorBody = parse("unknown_code_extra_fields.json");
    let failure = body.error;
    assert_eq!(failure.code, Code::parse("QUOTA_RECALIBRATING"));
    assert_eq!(failure.phase, Phase::Unknown);
    assert_eq!(failure.next, Next::Unknown);
    assert_eq!(failure.cleanup, CleanupState::Unknown);
    // No party is guessed for a code this build does not know.
    assert_eq!(failure.party(), aura_launch::wire::Party::Unknown);
    assert_eq!(
        failure.to_string(),
        "Cloud launch failed: boxd is recalibrating this account's quota. Launches resume \
         within the hour. (request 9c1e5d2a7b3f4e60a1b2c3d4e5f60718)"
    );
}
