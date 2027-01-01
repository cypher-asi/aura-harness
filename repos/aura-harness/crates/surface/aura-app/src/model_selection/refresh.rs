//! Reloading the live model lists and probing the local server.

use std::future::Future;

use aura_model::plan_models::{
    fetch_chatgpt_models, fetch_claude_models, fetch_grok_models, fetch_openrouter_models,
};

use super::*;

impl ModelSelection {
    /// Reload the model lists of the linked Claude and ChatGPT plans and
    /// OpenRouter account, concurrently. Returns a user-facing note (one
    /// line per provider) when a linked provider's list could not be
    /// loaded, then showing the list saved when it last loaded, else the
    /// built-in one; or when the selected ChatGPT model is not on its
    /// plan's list.
    pub async fn refresh_plans(&mut self, resolver: &dyn CredentialResolver) -> Option<String> {
        let linked = |provider| self.auth.can_use(provider);
        let (claude_listed, chatgpt_listed, grok_listed, openrouter_listed) = tokio::join!(
            listed_if(linked(ProviderKind::Claude), fetch_claude_models(resolver)),
            listed_if(
                linked(ProviderKind::Chatgpt),
                fetch_chatgpt_models(resolver)
            ),
            listed_if(linked(ProviderKind::Grok), fetch_grok_models(resolver)),
            listed_if(
                linked(ProviderKind::OpenRouter),
                fetch_openrouter_models(resolver)
            ),
        );
        let claude_note = match claude_listed {
            Some(listed) => self.plans_listed(listed),
            None => {
                self.set_backend_models(ModelBackend::Claude, Vec::new());
                None
            }
        };
        let chatgpt_note = match chatgpt_listed {
            Some(listed) => self.chatgpt_listed(listed),
            None => {
                self.set_backend_models(ModelBackend::Chatgpt, Vec::new());
                None
            }
        };
        let grok_note = match grok_listed {
            Some(listed) => self.grok_listed(listed),
            None => {
                self.set_backend_models(ModelBackend::Grok, Vec::new());
                None
            }
        };
        let openrouter_note = match openrouter_listed {
            Some(listed) => self.openrouter_listed(listed),
            None => {
                self.set_backend_models(ModelBackend::OpenRouter, Vec::new());
                None
            }
        };
        let notes: Vec<String> = [claude_note, chatgpt_note, grok_note, openrouter_note]
            .into_iter()
            .flatten()
            .collect();
        (!notes.is_empty()).then(|| notes.join("\n"))
    }

    /// Replace the live models of `backend` with `models`; an empty list
    /// means the built-in one.
    pub(super) fn set_backend_models(&mut self, backend: ModelBackend, models: Vec<ModelOption>) {
        self.plan_models.retain(|m| m.backend != backend);
        self.plan_models.extend(models);
    }

    /// Path beside `tui.json` named `file`, `None` without a prefs path.
    pub(super) fn saved_path(&self, file: &str) -> Option<PathBuf> {
        self.prefs_path
            .as_ref()
            .map(|prefs| prefs.with_file_name(file))
    }

    /// Take in the Claude plan's model list as `listed` just now, or why
    /// it could not be. Returns the Claude note of [`Self::refresh_plans`].
    pub(super) fn plans_listed(
        &mut self,
        listed: Result<Vec<ModelOption>, String>,
    ) -> Option<String> {
        let saved_at = self.saved_path(PLAN_MODELS_FILE);
        match listed {
            Ok(models) => {
                if let Some(path) = &saved_at {
                    save_plan_models(path, &models);
                }
                self.set_backend_models(ModelBackend::Claude, models);
                None
            }
            Err(problem) => {
                warn!(error = %problem, "Failed to list Claude plan models");
                let saved = saved_at
                    .as_deref()
                    .map(load_plan_models)
                    .unwrap_or_default();
                let shown = shown_list(saved.is_empty());
                self.set_backend_models(ModelBackend::Claude, saved);
                Some(format!(
                    "Couldn't load your Claude plan's model list ({problem}); {shown}. Any \
                     model works with /model claude/<model-id>."
                ))
            }
        }
    }

    /// Take in the Grok plan's model list as `listed` just now, or why it
    /// could not be.
    pub(super) fn grok_listed(
        &mut self,
        listed: Result<Vec<ModelOption>, String>,
    ) -> Option<String> {
        match listed {
            Ok(models) => {
                self.set_backend_models(ModelBackend::Grok, models);
                None
            }
            Err(problem) => {
                warn!(error = %problem, "Failed to list Grok plan models");
                self.set_backend_models(ModelBackend::Grok, Vec::new());
                Some(format!(
                    "Couldn't load your Grok plan's model list ({problem}); showing the built-in \
                     list. Any model works with /model grok/<model-id>."
                ))
            }
        }
    }

    /// Take in the OpenRouter account's model list as `listed` just now,
    /// or why it could not be, and publish the limits and prices it gives.
    /// Returns the OpenRouter note of [`Self::refresh_plans`].
    pub(super) fn openrouter_listed(
        &mut self,
        listed: Result<Vec<(ModelOption, LiveModelInfo)>, String>,
    ) -> Option<String> {
        let (problem, shown) =
            self.take_listing(ModelBackend::OpenRouter, OPENROUTER_MODELS_FILE, listed)?;
        warn!(error = %problem, "Failed to list OpenRouter models");
        Some(format!(
            "Couldn't load your OpenRouter account's model list ({problem}); {shown}. Any model \
             works with /model openrouter/<vendor>/<model>."
        ))
    }

    /// Take in the ChatGPT plan's model list as `listed` just now, or why
    /// it could not be, and publish the context windows it gives; a list
    /// with no models counts as one that could not be loaded. Returns the
    /// ChatGPT note of [`Self::refresh_plans`].
    pub(super) fn chatgpt_listed(
        &mut self,
        listed: Result<Vec<(ModelOption, LiveModelInfo)>, String>,
    ) -> Option<String> {
        let listed = listed.and_then(|entries| {
            if entries.is_empty() {
                Err("it listed no models".to_string())
            } else {
                Ok(entries)
            }
        });
        let Some((problem, shown)) =
            self.take_listing(ModelBackend::Chatgpt, CHATGPT_MODELS_FILE, listed)
        else {
            return self.unlisted_chatgpt_pick();
        };
        warn!(error = %problem, "Failed to list ChatGPT plan models");
        Some(format!(
            "Couldn't load your ChatGPT plan's model list ({problem}); {shown}. Any model works \
             with /model chatgpt/<model-id>."
        ))
    }

    /// The note for a selected ChatGPT model its plan's fresh list leaves
    /// out, naming the model `/model chatgpt` picks instead; `None` when
    /// the selected model is listed or not on the ChatGPT plan.
    fn unlisted_chatgpt_pick(&self) -> Option<String> {
        let listed = |id: &str| {
            self.plan_models
                .iter()
                .find(|m| m.backend == ModelBackend::Chatgpt && m.id.eq_ignore_ascii_case(id))
        };
        if backend_for(&self.current) != ModelBackend::Chatgpt || listed(&self.current).is_some() {
            return None;
        }
        let best = self.resolve("chatgpt").and_then(|id| listed(&id))?;
        Some(format!(
            "{} is no longer on your ChatGPT plan's model list, so ChatGPT may refuse it. Pick \
             one it lists with /model, such as {} (/model chatgpt).",
            self.current, best.label
        ))
    }

    /// Take in `backend`'s model list as `listed` just now and save it in
    /// `file`, or, when it could not be listed, the list saved there last;
    /// then publish the limits and prices that list gives. Returns why it
    /// could not be listed and how the note names the list shown then.
    fn take_listing(
        &mut self,
        backend: ModelBackend,
        file: &str,
        listed: Result<Vec<(ModelOption, LiveModelInfo)>, String>,
    ) -> Option<(String, &'static str)> {
        let saved_at = self.saved_path(file);
        let (entries, problem) = match listed {
            Ok(entries) => {
                if let Some(path) = &saved_at {
                    save_listed_models(path, &entries);
                }
                (entries, None)
            }
            Err(problem) => {
                let saved = saved_at
                    .as_deref()
                    .map(|path| load_listed_models(path, backend))
                    .unwrap_or_default();
                let shown = shown_list(saved.is_empty());
                (saved, Some((problem, shown)))
            }
        };
        if problem.is_none() || !entries.is_empty() {
            publish_listed_info(backend, &entries);
        }
        let models = entries.into_iter().map(|(option, _)| option).collect();
        self.set_backend_models(backend, models);
        problem
    }

    /// Re-probe the local model server.
    pub async fn refresh_local(&mut self) {
        self.local_status = model_catalog::probe_local_server(&self.local_url).await;
    }

    pub(super) fn installed_local(&self) -> &[String] {
        match &self.local_status {
            LocalServerStatus::Ready { models, .. } => models,
            _ => &[],
        }
    }
}

/// What `listing` gives when `linked`, its error as text; `None`, without
/// listing, when not.
async fn listed_if<T, E: std::fmt::Display>(
    linked: bool,
    listing: impl Future<Output = Result<T, E>>,
) -> Option<Result<T, String>> {
    if !linked {
        return None;
    }
    Some(listing.await.map_err(|e| e.to_string()))
}
