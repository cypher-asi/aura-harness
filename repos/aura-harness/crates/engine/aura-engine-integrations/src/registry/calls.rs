//! Agent tools: which an agent gets, and running one. Every call checks
//! the integration's Access and connection again, and a refusal is
//! audited by a store that keeps an audit ([`SecretStore::note_refused`]).
//!
//! A cloud agent's call comes through the hub ([`Registry::call_from_cloud`],
//! phase C2): only an integration whose manifest says
//! [`CloudTools::OnHub`] runs it, with the credential the hub keeps, read
//! as [`Reader::CloudAgent`].

use super::{blocking, Registry};
use crate::error::IntegrationError;
use crate::id::IntegrationId;
use crate::integration::Status;
use crate::manifest::CloudTools;
use crate::secret::{Reader, Refusal, SecretStore};
use crate::tools::IntegrationTool;
use std::sync::Arc;

impl Registry {
    /// The tools agent `agent` (hex id), a member of `channel` if any,
    /// gets: those of every connected integration its access allows.
    pub async fn tools_for(
        self: &Arc<Self>,
        agent: &str,
        channel: Option<&str>,
    ) -> Vec<IntegrationTool> {
        let mut tools = Vec::new();
        for integration in &self.integrations {
            let manifest = integration.manifest();
            if manifest.tools.is_empty() || !self.access(&manifest.id).allows(agent, channel) {
                continue;
            }
            if !self
                .status(manifest.id.as_str())
                .await
                .is_ok_and(|s| s.is_connected())
            {
                continue;
            }
            for spec in &manifest.tools {
                tools.push(IntegrationTool::new(
                    Arc::clone(self),
                    manifest,
                    spec,
                    (agent, channel),
                ));
            }
        }
        tools
    }

    /// [`Self::tools_for`] without calls, for code that can't wait:
    /// the tools of the integrations `connected` says are connected (a
    /// snapshot of [`Self::status`]) that `agent` may use. Each call
    /// still checks connection and access again.
    pub fn tools_where(
        self: &Arc<Self>,
        (agent, channel): (&str, Option<&str>),
        connected: impl Fn(&IntegrationId) -> bool,
    ) -> Vec<IntegrationTool> {
        self.integrations
            .iter()
            .map(|integration| integration.manifest())
            .filter(|manifest| {
                connected(&manifest.id) && self.access(&manifest.id).allows(agent, channel)
            })
            .flat_map(|manifest| {
                manifest.tools.iter().map(move |spec| {
                    IntegrationTool::new(Arc::clone(self), manifest, spec, (agent, channel))
                })
            })
            .collect()
    }

    /// Run `id`'s tool `tool` for `agent` in `channel`: checked against
    /// its access and connection again, within the tool's time limit.
    ///
    /// # Errors
    /// Unknown integration or tool, not allowed, not connected, timed
    /// out, or the tool failed.
    pub async fn call(
        &self,
        id: &str,
        tool: &str,
        args: serde_json::Value,
        (agent, channel): (&str, Option<&str>),
    ) -> Result<serde_json::Value, IntegrationError> {
        let reader = Reader::Agent {
            agent: agent.to_string(),
            channel: channel.map(str::to_string),
        };
        self.call_as(id, tool, args, (agent, channel), reader).await
    }

    /// Run `id`'s tool `tool` for cloud agent `agent` (hex id), whose
    /// node sent the call to the hub (phase C2). As [`Self::call`] with
    /// no channel, as a local agent's calls have today, after checking
    /// that `id` runs its tools for cloud agents.
    ///
    /// # Errors
    /// [`IntegrationError::NotForCloud`] for an integration that
    /// doesn't, and [`Self::call`]'s.
    pub async fn call_from_cloud(
        &self,
        id: &str,
        tool: &str,
        args: serde_json::Value,
        agent: &str,
    ) -> Result<serde_json::Value, IntegrationError> {
        let manifest = self.find(id)?.manifest();
        let reader = Reader::CloudAgent {
            agent: agent.to_string(),
        };
        if manifest.cloud_tools != CloudTools::OnHub {
            self.note_refused(&manifest.id, reader, Refusal::NotForCloud)
                .await;
            return Err(IntegrationError::NotForCloud {
                id: manifest.id.clone(),
            });
        }
        self.call_as(id, tool, args, (agent, None), reader).await
    }

    /// [`Self::call`], with the credential read for `reader`.
    async fn call_as(
        &self,
        id: &str,
        tool: &str,
        args: serde_json::Value,
        (agent, channel): (&str, Option<&str>),
        reader: Reader,
    ) -> Result<serde_json::Value, IntegrationError> {
        let integration = self.find(id)?;
        let manifest = integration.manifest();
        let spec = manifest
            .tool(tool)
            .ok_or_else(|| IntegrationError::UnknownTool {
                id: manifest.id.clone(),
                tool: tool.to_string(),
            })?;
        if !self.access(&manifest.id).allows(agent, channel) {
            self.note_refused(&manifest.id, reader, Refusal::Access)
                .await;
            return Err(IntegrationError::Denied {
                id: manifest.id.clone(),
            });
        }
        if let Status::NotConnected { hint } | Status::Misconfigured { why: hint } =
            self.status(id).await?
        {
            return Err(IntegrationError::NotConnected {
                id: manifest.id.clone(),
                hint,
            });
        }
        let ctx = self.context_for(id, reader).await?;
        let ctx = ctx
            .clone()
            .with_timeout(spec.timeout.unwrap_or(ctx.timeout()))
            .with_caller(agent);
        ctx.timed(integration.call_tool(&ctx, tool, args)).await
    }

    /// Tell the store `reader` was refused a call of `id` for `why`, off
    /// the async threads. Its own failure is logged by the store; the
    /// refusal stands either way.
    async fn note_refused(&self, id: &IntegrationId, reader: Reader, why: Refusal) {
        let (secrets, id) = (Arc::clone(&self.secrets), id.clone());
        let noted = blocking(move || {
            SecretStore::note_refused(secrets.as_ref(), &id, &reader, why);
            Ok(())
        })
        .await;
        if let Err(error) = noted {
            tracing::warn!(%error, "couldn't record a refused integration call");
        }
    }
}
