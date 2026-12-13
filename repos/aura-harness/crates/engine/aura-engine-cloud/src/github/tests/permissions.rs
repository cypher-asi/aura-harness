//! What each kind of token asks GitHub for, and what the merge queue
//! runner's goes without while the installation refuses it.

use super::*;

/// A read-only token asks for `contents: read` alone, with no workflows
/// retry, by name or by pinned id.
#[tokio::test]
async fn a_read_token_asks_for_contents_read_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mock: Shared = Arc::default();
    mock.lock().installed.insert("acme/app".into(), 99);
    mock.lock().refused = vec!["workflows", "statuses"];
    let base = serve(Arc::clone(&mock)).await;
    let github = GithubApp::with_api(app_config(dir.path()), base).expect("app");
    let repo = RepoRef::from_full_name("acme/app").expect("repo");

    let token = github.mint_read(&repo, None).await.expect("read mint");
    assert_eq!(token.token.as_str(), "ghs_minted_99");
    assert_eq!(token.repository_id, 17);
    github
        .mint_read(&repo, Some(17))
        .await
        .expect("pinned read mint");

    let mock = mock.lock();
    assert_eq!(
        mock.token_requests,
        [
            json!({"repositories": ["app"], "permissions": {"contents": "read"}}),
            json!({"repository_ids": [17], "permissions": {"contents": "read"}}),
        ]
    );
}

/// The merge queue runner's token asks for Workflows and Commit statuses
/// write. An installation that hasn't approved one still gets a token for
/// everything else, and the first mint after its approval has it, with no
/// setting and no restart. A member's mint asks for neither: no retry.
#[tokio::test]
async fn optional_permissions_are_dropped_only_while_the_installation_refuses_them() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mock: Shared = Arc::default();
    mock.lock().installed.insert("acme/app".into(), 5);
    mock.lock().refused = vec!["workflows"];
    let base = serve(Arc::clone(&mock)).await;
    let github = GithubApp::with_api(app_config(dir.path()), base).expect("app");
    let repo = RepoRef::from_remote("https://github.com/acme/app").expect("repo");
    let land = GithubApp::land_permissions();
    let without = |names: &[&str]| -> Value {
        let mut fewer = land.clone();
        if let Some(map) = fewer.as_object_mut() {
            names.iter().for_each(|name| _ = map.remove(*name));
        }
        fewer
    };
    let asked = |mock: &Shared| -> Vec<Value> {
        let mut mock = mock.lock();
        let asked = mock.token_requests.drain(..);
        asked.map(|body| body["permissions"].clone()).collect()
    };

    github.mint(&repo).await.expect("member mint");
    let member = without(&["workflows", "statuses"]);
    assert_eq!(asked(&mock), [member], "no workflows or statuses, no retry");
    let token = github.mint_land(&repo, None).await.expect("land mint");
    assert_eq!(token.token.as_str(), "ghs_minted_5");
    assert_eq!(asked(&mock), [land.clone(), without(&["workflows"])]);

    // Without Commit statuses the runner keeps landing, without its status.
    mock.lock().refused = vec!["statuses"];
    github.mint_land(&repo, None).await.expect("no statuses");
    let tried = [
        land.clone(),
        without(&["workflows"]),
        without(&["statuses"]),
    ];
    assert_eq!(asked(&mock), tried);
    mock.lock().refused = vec!["workflows", "statuses"];
    github.mint_land(&repo, None).await.expect("neither");
    assert_eq!(
        asked(&mock).last(),
        Some(&without(&["workflows", "statuses"]))
    );

    mock.lock().refused.clear();
    let token = github.mint_land(&repo, Some(17)).await;
    assert_eq!(token.expect("pinned land mint").repository_id, 17);
    let mock = mock.lock();
    assert_eq!(mock.token_requests.len(), 1);
    assert_eq!(mock.token_requests[0]["permissions"], land);
    assert_eq!(mock.token_requests[0]["repository_ids"], json!([17]));
}
