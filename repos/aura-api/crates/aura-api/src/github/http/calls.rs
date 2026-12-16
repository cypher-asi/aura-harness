//! The [`GithubApi`] calls of [`HttpGithub`].

use super::{read_bounded, transport, Auth, HttpGithub, MAX_MESSAGE};
use crate::github::api::{
    parse_timestamp_ms, role_of, Collaborator, GhToken, GithubApi, GithubError, GithubUser,
    Installation, MintAsk, Minted, RepoAccess, RepoName, RepoTarget, RulesetRef, UserInstallation,
};
use async_trait::async_trait;
use aura_hub_client::github::AppView;
use reqwest::{header, Method};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The roles GitHub names in `role_name` that [`Collaborator::role`]
/// keeps as they are.
const ROLES: [&str; 6] = ["admin", "maintain", "write", "triage", "read", "none"];

#[async_trait]
impl GithubApi for HttpGithub {
    async fn app(&self) -> Result<AppView, GithubError> {
        if let Some(app) = self.cached_app() {
            return Ok(app);
        }
        let call = "GET /app";
        let answer = self
            .send(call, Method::GET, &self.api_url("/app"), Auth::App, None)
            .await?;
        let slug = answer["slug"]
            .as_str()
            .filter(|slug| plain_login(slug))
            .ok_or(GithubError::Malformed { call })?
            .to_string();
        let bot = self.api_url(&format!("/users/{slug}%5Bbot%5D"));
        let bot_id = match self
            .send("GET /users/{bot}", Method::GET, &bot, Auth::None, None)
            .await
        {
            Ok(user) => user["id"].as_u64(),
            Err(error) => {
                tracing::warn!(%error, "the App's bot id could not be read");
                None
            }
        };
        let app = AppView {
            slug,
            bot_id,
            app_id: answer["id"].as_u64(),
        };
        if app.bot_id.is_some() {
            self.cache_app(&app);
        }
        Ok(app)
    }

    async fn exchange_code(&self, code: &str) -> Result<GhToken, GithubError> {
        let call = "POST /login/oauth/access_token";
        let url = format!(
            "{}/login/oauth/access_token",
            self.urls.web.trim_end_matches('/')
        );
        let body = json!({
            "client_id": self.client_id,
            "client_secret": self.client_secret.expose(),
            "code": code,
        });
        let response = self
            .client
            .post(url)
            .header(header::ACCEPT, "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| transport(call, &e))?;
        let status = response.status().as_u16();
        let bytes = read_bounded(call, response).await?;
        let answer: Value =
            serde_json::from_slice(&bytes).map_err(|_| GithubError::Malformed { call })?;
        if let Some(token) = answer["access_token"].as_str().filter(|t| !t.is_empty()) {
            return Ok(GhToken::new(token));
        }
        let message = answer["error_description"]
            .as_str()
            .or_else(|| answer["error"].as_str())
            .unwrap_or("no access token");
        Err(GithubError::Refused {
            call,
            status,
            message: message.chars().take(MAX_MESSAGE).collect(),
        })
    }

    async fn user(&self, token: &GhToken) -> Result<GithubUser, GithubError> {
        let call = "GET /user";
        let user = self
            .send(
                call,
                Method::GET,
                &self.api_url("/user"),
                Auth::Token(token),
                None,
            )
            .await?;
        github_user(&user).ok_or(GithubError::Malformed { call })
    }

    async fn user_installations(
        &self,
        token: &GhToken,
    ) -> Result<Vec<UserInstallation>, GithubError> {
        let call = "GET /user/installations";
        let items = self
            .pages(
                call,
                "/user/installations",
                Auth::Token(token),
                Some("installations"),
            )
            .await?;
        items
            .iter()
            .map(|item| {
                Some(UserInstallation {
                    id: item["id"].as_u64()?,
                    account: item["account"]["login"].as_str()?.to_string(),
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(GithubError::Malformed { call })
    }

    async fn installation_repos(
        &self,
        token: &GhToken,
        installation_id: u64,
    ) -> Result<Vec<RepoAccess>, GithubError> {
        let call = "GET /user/installations/{id}/repositories";
        let path = format!("/user/installations/{installation_id}/repositories");
        let items = self
            .pages(call, &path, Auth::Token(token), Some("repositories"))
            .await?;
        items
            .iter()
            .map(|item| {
                Some(RepoAccess {
                    id: item["id"].as_u64()?,
                    full_name: item["full_name"].as_str()?.to_string(),
                    role: role_of(&item["permissions"]).to_string(),
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(GithubError::Malformed { call })
    }

    async fn repo_installation(
        &self,
        repo: &RepoName,
    ) -> Result<Option<Installation>, GithubError> {
        let call = "GET /repos/{o}/{r}/installation";
        let url = self.api_url(&format!("/repos/{}/{}/installation", repo.owner, repo.name));
        let answer = match self.send(call, Method::GET, &url, Auth::App, None).await {
            Ok(answer) => answer,
            Err(error) if error.is_status(404) => return Ok(None),
            Err(error) => return Err(error),
        };
        let id = answer["id"]
            .as_u64()
            .ok_or(GithubError::Malformed { call })?;
        Ok(Some(Installation {
            id,
            account: answer["account"]["login"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            permissions: permission_map(&answer["permissions"]),
        }))
    }

    async fn mint(&self, ask: &MintAsk) -> Result<Minted, GithubError> {
        let call = "POST /app/installations/{id}/access_tokens";
        let url = self.api_url(&format!(
            "/app/installations/{}/access_tokens",
            ask.installation_id
        ));
        let mut body = Map::new();
        match &ask.repository {
            RepoTarget::Name(name) => body.insert("repositories".into(), json!([name])),
            RepoTarget::Id(id) => body.insert("repository_ids".into(), json!([id])),
        };
        body.insert("permissions".into(), json!(ask.permissions));
        let answer = self
            .send(
                call,
                Method::POST,
                &url,
                Auth::App,
                Some(&Value::Object(body)),
            )
            .await?;
        minted(&answer).ok_or(GithubError::Malformed { call })
    }

    async fn collaborator(
        &self,
        token: &GhToken,
        repo: &RepoName,
        login: &str,
    ) -> Result<Option<Collaborator>, GithubError> {
        let call = "GET /repos/{o}/{r}/collaborators/{login}/permission";
        if !plain_login(login) {
            return Ok(None);
        }
        let url = self.api_url(&format!(
            "/repos/{}/{}/collaborators/{login}/permission",
            repo.owner, repo.name
        ));
        let answer = match self
            .send(call, Method::GET, &url, Auth::Token(token), None)
            .await
        {
            Ok(answer) => answer,
            Err(error) if error.is_status(404) => return Ok(None),
            Err(error) => return Err(error),
        };
        let user_id = answer["user"]["id"]
            .as_u64()
            .ok_or(GithubError::Malformed { call })?;
        let role = answer["role_name"]
            .as_str()
            .filter(|role| ROLES.contains(role))
            .or_else(|| answer["permission"].as_str())
            .unwrap_or("none")
            .to_string();
        Ok(Some(Collaborator { user_id, role }))
    }

    async fn revoke(&self, token: &GhToken) -> Result<(), GithubError> {
        let call = "DELETE /installation/token";
        let url = self.api_url("/installation/token");
        self.send(call, Method::DELETE, &url, Auth::Token(token), None)
            .await
            .map(|_| ())
    }

    async fn rulesets(
        &self,
        token: &GhToken,
        repo: &RepoName,
    ) -> Result<Vec<RulesetRef>, GithubError> {
        let call = "GET /repos/{o}/{r}/rulesets";
        let path = format!(
            "/repos/{}/{}/rulesets?includes_parents=false",
            repo.owner, repo.name
        );
        let items = self.pages(call, &path, Auth::Token(token), None).await?;
        items
            .iter()
            .map(|item| {
                Some(RulesetRef {
                    id: item["id"].as_u64()?,
                    name: item["name"].as_str()?.to_string(),
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(GithubError::Malformed { call })
    }

    async fn create_ruleset(
        &self,
        token: &GhToken,
        repo: &RepoName,
        body: &Value,
    ) -> Result<u64, GithubError> {
        let call = "POST /repos/{o}/{r}/rulesets";
        let url = self.api_url(&format!("/repos/{}/{}/rulesets", repo.owner, repo.name));
        let answer = self
            .send(call, Method::POST, &url, Auth::Token(token), Some(body))
            .await?;
        answer["id"].as_u64().ok_or(GithubError::Malformed { call })
    }

    async fn update_ruleset(
        &self,
        token: &GhToken,
        repo: &RepoName,
        id: u64,
        body: &Value,
    ) -> Result<(), GithubError> {
        let call = "PUT /repos/{o}/{r}/rulesets/{id}";
        let url = self.api_url(&format!(
            "/repos/{}/{}/rulesets/{id}",
            repo.owner, repo.name
        ));
        self.send(call, Method::PUT, &url, Auth::Token(token), Some(body))
            .await
            .map(|_| ())
    }
}

/// Whether `login` is a plain GitHub login or App slug: 1 to 100
/// letters, digits and `-`.
fn plain_login(login: &str) -> bool {
    (1..=100).contains(&login.len())
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn github_user(user: &Value) -> Option<GithubUser> {
    Some(GithubUser {
        id: user["id"].as_u64()?,
        login: user["login"]
            .as_str()
            .filter(|l| plain_login(l))?
            .to_string(),
    })
}

/// A `permissions` object as name to `read` or `write`.
fn permission_map(permissions: &Value) -> BTreeMap<String, String> {
    permissions
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(name, level)| Some((name.clone(), level.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// The token in an access-token answer, restricted to one repository.
fn minted(answer: &Value) -> Option<Minted> {
    let [repo] = answer["repositories"].as_array()?.as_slice() else {
        return None;
    };
    Some(Minted {
        token: GhToken::new(answer["token"].as_str()?),
        expires_at_ms: parse_timestamp_ms(answer["expires_at"].as_str()?)?,
        repository_id: repo["id"].as_u64()?,
        full_name: repo["full_name"].as_str()?.to_string(),
        permissions: permission_map(&answer["permissions"]),
    })
}
