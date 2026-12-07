//! Hub-only hosting integrations. Providers validate target identity and project
//! successful JSON onto public fields; this boundary owns credentials and I/O.

mod heroku;
#[cfg(test)]
mod login_tests;
mod render;
mod vercel;

use crate::context::IntegrationContext;
use crate::error::IntegrationError;
use crate::id::IntegrationId;
use crate::integration::{HealthReport, Integration};
use crate::manifest::{
    AuthKind, CloudTools, ConfigField, FieldKind, KeyAuth, Manifest, ToolEffect, ToolSpec,
};
use async_trait::async_trait;
use serde_json::{json, Value};

const MAX_RESPONSE: usize = 1024 * 1024;
const UNCERTAIN: &str =
    "Deployment outcome is uncertain; inspect deployment history before trying again";

#[derive(Clone, Copy)]
enum Provider {
    Heroku,
    Render,
    Vercel,
}

pub(super) struct Hosting {
    provider: Provider,
    manifest: Manifest,
}

impl Hosting {
    pub(super) fn heroku() -> Self {
        Self::new(Provider::Heroku)
    }

    pub(super) fn render() -> Self {
        Self::new(Provider::Render)
    }
    pub(super) fn vercel() -> Self {
        Self::new(Provider::Vercel)
    }

    fn new(provider: Provider) -> Self {
        let (id, name, env, hint, source) = match provider {
            Provider::Heroku => (
                "heroku",
                "Heroku",
                "HEROKU_API_KEY",
                "Reveal the API Key in https://dashboard.heroku.com/account and paste it here",
                "source_url",
            ),
            Provider::Render => (
                "render-hosting",
                "Render Hosting",
                "RENDER_API_KEY",
                "Create a Render API key in account settings",
                "revision",
            ),
            Provider::Vercel => (
                "vercel",
                "Vercel",
                "VERCEL_TOKEN",
                "Create a Vercel token scoped to the configured team",
                "deployment_id",
            ),
        };
        let mut manifest = Manifest::new(IntegrationId::builtin(id), name);
        manifest.description = format!("Discover hosting targets and deploy on {name}");
        manifest.provides = vec!["deployment history".into(), "deployments".into()];
        manifest.auth = AuthKind::ApiKey(KeyAuth {
            label: "API token".into(),
            env: vec![env.into()],
            hint: hint.into(),
        });
        manifest.cloud_tools = CloudTools::OnHub;
        if matches!(provider, Provider::Vercel) {
            let mut team = ConfigField::new("team_id", "Team ID", FieldKind::Text);
            team.required = true;
            manifest.config.push(team);
        }
        manifest.tools = if matches!(provider, Provider::Heroku) {
            heroku::tools()
        } else {
            hosting_tools(source)
        };
        Self { provider, manifest }
    }
}

fn hosting_tools(source: &str) -> Vec<ToolSpec> {
    vec![
        spec(
            "list_targets",
            "List a page of hosting targets",
            &[],
            &["cursor"],
            ToolEffect::Read,
        ),
        spec(
            "list_deployments",
            "List a page of deployments for a target",
            &["target_id"],
            &["cursor"],
            ToolEffect::Read,
        ),
        spec(
            "deploy",
            "Deploy the specified source to the named target and environment",
            &["target_id", "target_name", "environment", source],
            &[],
            ToolEffect::Write,
        ),
    ]
}

fn spec(
    name: &str,
    description: &str,
    required: &[&str],
    optional: &[&str],
    effect: ToolEffect,
) -> ToolSpec {
    let properties: serde_json::Map<_, _> = required
        .iter()
        .chain(optional)
        .map(|key| ((*key).to_string(), json!({"type":"string", "minLength":1})))
        .collect();
    ToolSpec {
        name: name.into(),
        description: description.into(),
        effect,
        timeout: None,
        on_node: None,
        input_schema: json!({"type":"object", "required":required, "properties":properties, "additionalProperties":false}),
    }
}

#[async_trait]
impl Integration for Hosting {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn health(&self, ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
        self.call_tool(ctx, "list_targets", json!({})).await?;
        Ok(HealthReport::new("Hosting targets accessible"))
    }

    async fn call_tool(
        &self,
        ctx: &IntegrationContext,
        tool: &str,
        args: Value,
    ) -> Result<Value, IntegrationError> {
        if self.manifest.tool(tool).is_none() {
            return Err(IntegrationError::UnknownTool {
                id: ctx.id().clone(),
                tool: tool.into(),
            });
        }
        let api = Api::new(ctx, tool, self.provider)?;
        ctx.timed(async {
            match self.provider {
                Provider::Heroku => heroku::call(&api, tool, &args).await,
                Provider::Render => render::call(&api, tool, &args).await,
                Provider::Vercel => vercel::call(&api, tool, &args).await,
            }
        })
        .await
        .map_err(|err| match err {
            IntegrationError::Timeout { .. } if tool == "deploy" => api.failure(UNCERTAIN),
            other => other,
        })
    }
}

struct Api<'a> {
    ctx: &'a IntegrationContext,
    tool: &'a str,
    base: &'a str,
    token: &'a str,
    team: Option<&'a str>,
    http: reqwest::Client,
}

impl<'a> Api<'a> {
    fn new(
        ctx: &'a IntegrationContext,
        tool: &'a str,
        provider: Provider,
    ) -> Result<Self, IntegrationError> {
        let (base, team) = match provider {
            Provider::Heroku => ("https://api.heroku.com", None),
            Provider::Render => ("https://api.render.com", None),
            Provider::Vercel => {
                let team = ctx
                    .config("team_id")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| IntegrationError::BadConfig {
                        id: ctx.id().clone(),
                        key: "team_id".into(),
                        message: "Team ID is required".into(),
                    })?;
                ("https://api.vercel.com", Some(team))
            }
        };
        #[cfg(test)]
        let base = ctx
            .config("test_origin")
            .unwrap_or(base)
            .trim_end_matches('/');
        let token = ctx
            .require_secret("Configure a hosting API token")?
            .expose();
        let mut headers = reqwest::header::HeaderMap::new();
        if matches!(provider, Provider::Heroku) {
            headers.insert(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static(heroku::ACCEPT),
            );
        }
        let http = reqwest::Client::builder()
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| IntegrationError::Network {
                id: ctx.id().clone(),
                message: "Could not initialize hosting client".into(),
            })?;
        Ok(Self {
            ctx,
            tool,
            base,
            team,
            token,
            http,
        })
    }

    fn team_id(&self) -> Option<&str> {
        self.team
    }

    fn bad(&self, message: &str) -> IntegrationError {
        IntegrationError::BadArgs {
            id: self.ctx.id().clone(),
            tool: self.tool.into(),
            message: message.into(),
        }
    }

    fn failure(&self, message: &str) -> IntegrationError {
        IntegrationError::Other {
            id: self.ctx.id().clone(),
            message: message.into(),
        }
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, IntegrationError> {
        self.request(path, query, None, None).await.map(|(v, _)| v)
    }

    async fn post(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: &Value,
    ) -> Result<Value, IntegrationError> {
        self.request(path, query, Some(body), None)
            .await
            .map(|(v, _)| v)
    }

    async fn request(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
        range: Option<&str>,
    ) -> Result<(Value, Option<String>), IntegrationError> {
        if !path.starts_with('/')
            || path.starts_with("//")
            || path.contains(['\\', '?', '#'])
            || path.chars().any(char::is_control)
        {
            return Err(self.bad("Expected a provider API path"));
        }
        let url = format!("{}{path}", self.base);
        let mut req = match body {
            None => self.http.get(url),
            Some(body) => self.http.post(url).json(body),
        };
        if let Some(range) = range {
            if !valid_range(range) {
                return Err(self.bad("Invalid range cursor"));
            }
            req = req.header(reqwest::header::RANGE, range);
        }
        let error = |message| self.failure(if body.is_some() { UNCERTAIN } else { message });
        let res = req
            .query(query)
            .bearer_auth(self.token)
            .send()
            .await
            .map_err(|_| error("Hosting request failed"))?;
        self.decode_response(res, body.is_some()).await
    }

    async fn decode_response(
        &self,
        mut res: reqwest::Response,
        write: bool,
    ) -> Result<(Value, Option<String>), IntegrationError> {
        let error = |message| self.failure(if write { UNCERTAIN } else { message });
        let status = res.status();
        if !status.is_success() {
            return Err(IntegrationError::Http {
                id: self.ctx.id().clone(),
                status: status.as_u16(),
                message: if write {
                    UNCERTAIN
                } else {
                    "Hosting request was unsuccessful"
                }
                .into(),
            });
        }
        let next_range = res
            .headers()
            .get("next-range")
            .map(|value| {
                value
                    .to_str()
                    .ok()
                    .filter(|s| valid_range(s))
                    .map(str::to_owned)
                    .ok_or_else(|| error("Invalid hosting range cursor"))
            })
            .transpose()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|_| error("Incomplete hosting response"))?
        {
            if chunk.len() > MAX_RESPONSE - bytes.len() {
                return Err(error("Hosting response too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let value =
            serde_json::from_slice(&bytes).map_err(|_| error("Invalid hosting response"))?;
        Ok((value, next_range))
    }
}

fn valid_range(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 1024 && s.bytes().all(|b| (32..127).contains(&b))
}
