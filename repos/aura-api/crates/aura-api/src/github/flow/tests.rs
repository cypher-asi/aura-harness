use super::*;
use crate::github::fake::{FakeGithub, NOT_GRANTED};
use std::sync::Arc;

const ALL: &[(&str, &str)] = &[
    ("contents", "write"),
    ("pull_requests", "write"),
    ("workflows", "write"),
    ("statuses", "write"),
    ("administration", "write"),
    ("metadata", "read"),
];

fn service(fake: &FakeGithub) -> GithubService {
    GithubService::new(
        Arc::new(fake.clone()),
        4242,
        "Iv1.c",
        "secret",
        "https://api.aura.test",
    )
}

fn link() -> GithubLink {
    GithubLink {
        github_user_id: 7,
        login: "octo".into(),
        linked_at_ms: 1,
        repos: Vec::new(),
    }
}

fn ask(access: TokenAccess) -> TokenAsk {
    TokenAsk {
        repo: "acme/app".into(),
        repository_id: None,
        access,
    }
}

fn installed(permissions: &[(&str, &str)], role: &str) -> FakeGithub {
    let fake = FakeGithub::default();
    fake.install(5, "acme", permissions, &[(11, "acme/app")]);
    fake.set_role("acme/app", "octo", 7, role);
    fake
}

#[tokio::test]
async fn recovery_mints_only_the_enrolled_project_for_its_current_writer() {
    let fake = FakeGithub::default();
    fake.install(5, "cypher-asi", ALL, &[(PROJECT_ID, PROJECT)]);
    fake.set_role(PROJECT, "octo", 7, "write");
    let github = service(&fake);
    for access in [TokenAccess::Read, TokenAccess::Member] {
        let mint = github.recovery_token(&link(), access).await.unwrap();
        assert_eq!(mint.repository_id, PROJECT_ID);
        assert_eq!(mint.full_name, PROJECT);
        assert_eq!(mint.permissions.len(), 1);
        assert_eq!(
            mint.permissions["contents"],
            permissions_for(access)["contents"]
        );
    }
    assert!(github
        .recovery_token(&link(), TokenAccess::Land)
        .await
        .is_err());
    fake.set_role(PROJECT, "octo", 7, "read");
    assert!(github
        .recovery_token(&link(), TokenAccess::Read)
        .await
        .is_err());
}

#[test]
fn each_access_asks_for_its_permissions() {
    let names = |access| permissions_for(access).into_iter().collect::<Vec<_>>();
    let pair = |n: &str, l: &str| (n.to_string(), l.to_string());
    assert_eq!(
        names(TokenAccess::Member),
        [pair("contents", "write"), pair("pull_requests", "write")]
    );
    assert_eq!(
        names(TokenAccess::Land),
        [
            pair("contents", "write"),
            pair("pull_requests", "write"),
            pair("statuses", "write"),
            pair("workflows", "write"),
        ]
    );
    assert_eq!(names(TokenAccess::Read), [pair("contents", "read")]);
}

#[test]
fn roles_allow_by_access() {
    for role in ["admin", "maintain", "write"] {
        assert!(role_allows(role, TokenAccess::Member), "{role}");
        assert!(role_allows(role, TokenAccess::Land), "{role}");
    }
    assert!(!role_allows("triage", TokenAccess::Member));
    assert!(!role_allows("read", TokenAccess::Land));
    assert!(role_allows("read", TokenAccess::Read));
    assert!(!role_allows("none", TokenAccess::Read));
}

#[test]
fn only_plain_branches_are_taken() {
    for good in ["main", "release/1.2", "feat_x-y"] {
        assert!(plain_branch(good), "{good}");
    }
    for bad in [
        "", "-x", ".x", "/x", "x/", "a..b", "a//b", "x.lock", "a b", "a~b", "a:b",
    ] {
        assert!(!plain_branch(bad), "{bad}");
    }
}

#[test]
fn the_ruleset_pins_the_queue_status_to_the_app_with_no_bypass() {
    let body = ruleset_body("main", 4242);
    assert_eq!(body["name"], RULESET_NAME);
    assert_eq!(
        body["conditions"]["ref_name"]["include"],
        json!(["refs/heads/main"])
    );
    assert_eq!(body["bypass_actors"], json!([]));
    let check = &body["rules"][2]["parameters"]["required_status_checks"][0];
    assert_eq!(check["context"], QUEUE_STATUS_CONTEXT);
    assert_eq!(check["integration_id"], 4242);
}

#[tokio::test]
async fn a_land_token_drops_what_the_installation_lacks() {
    let fake = installed(
        &[
            ("contents", "write"),
            ("pull_requests", "write"),
            ("workflows", "write"),
        ],
        "write",
    );
    let minted = service(&fake)
        .token(&link(), &ask(TokenAccess::Land))
        .await
        .unwrap();
    assert!(minted.workflows);
    assert!(!minted.statuses);
    let mints = fake.state().mints.clone();
    assert_eq!(mints.len(), 2, "refused once, then without statuses");
    assert!(mints[0].permissions.contains_key("statuses"));
    assert!(!mints[1].permissions.contains_key("statuses"));
    assert!(mints[1].permissions.contains_key("workflows"));
}

#[tokio::test]
async fn a_member_token_never_drops_contents() {
    let fake = installed(&[("contents", "read")], "write");
    let refused = service(&fake)
        .token(&link(), &ask(TokenAccess::Member))
        .await
        .unwrap_err();
    assert!(
        matches!(&refused, Refusal::Github(GithubError::Refused { status: 422, message, .. }) if message == NOT_GRANTED),
        "{refused}"
    );
    assert_eq!(fake.state().mints.len(), 1);
}

#[tokio::test]
async fn another_github_user_under_the_login_gets_nothing() {
    let fake = installed(ALL, "admin");
    fake.set_role("acme/app", "octo", 8, "admin");
    let refused = service(&fake)
        .token(&link(), &ask(TokenAccess::Member))
        .await
        .unwrap_err();
    assert!(matches!(refused, Refusal::NoAccess(_)), "{refused}");
    let state = fake.state();
    assert_eq!(state.revoked.len(), 1);
    assert!(state.tokens.is_empty());
}

#[tokio::test]
async fn a_token_by_repository_id_names_the_id() {
    let fake = installed(ALL, "write");
    let mut by_id = ask(TokenAccess::Read);
    by_id.repository_id = Some(11);
    let minted = service(&fake).token(&link(), &by_id).await.unwrap();
    assert_eq!(minted.repository_id, 11);
    assert_eq!(fake.state().mints[0].repository, RepoTarget::Id(11));
}
