//! Commit credit for this hub's agents: the user's GitHub account and
//! their choice ([`CreditMode`], the GitHub integration's
//! `commit_credit` setting), read at each [`Integrations::refresh`] and
//! handed on:
//!
//! - to local agents' git tools, per agent, as its [`CommitCredit`]
//!   (`harness/kernel.rs`): the agent `<CODE> (aura)` with the GitHub App
//!   bot's email as author, the user as co-author;
//! - to the cloud hub ([`aura_engine_cloud::hub::CloudHub::set_commit_user`]),
//!   which puts the credit in each machine's claim. Machines never look
//!   the user up: their token is the App's, which can't read the user.
//!
//! Nothing is invented. Without the user's account (no GitHub token in
//! the panel and no `gh auth login`), commits go on as before and a WARN
//! names what is missing. Without the App's bot, a local agent's commits
//! keep git's own author: that is the user, who is credited already.

use super::Integrations;
use aura_core_types::commit_credit::{CommitCredit, CreditInputs, CreditMode, GitHubAccount};
use aura_engine_integrations::builtin::{GitHub, COMMIT_CREDIT};
use std::sync::Arc;
use tracing::{info, warn};

/// What credit is resolved from, kept between refreshes.
#[derive(Debug, Clone, Default)]
pub(super) struct CreditState {
    pub(super) account: Option<GitHubAccount>,
    pub(super) mode: CreditMode,
    /// The GitHub App bot's noreply email, once the cloud hub knows it
    pub(super) bot_email: Option<String>,
    /// Whether the missing-account warning was logged
    pub(super) warned: bool,
}

impl Integrations {
    /// Read the user's GitHub account and credit setting again, and hand
    /// them to the cloud hub when one is attached.
    pub(super) async fn refresh_credit(&self) {
        let (account, mode) = match self.registry.context("github").await {
            Ok(ctx) => {
                let mode = ctx
                    .config(COMMIT_CREDIT)
                    .map(CreditMode::parse)
                    .unwrap_or_default();
                (GitHub::new(false).account(&ctx).await, mode)
            }
            Err(_) => (None, CreditMode::default()),
        };
        let first_miss = {
            let mut state = super::write(&self.credit);
            let first_miss = account.is_none() && !state.warned;
            state.warned |= account.is_none();
            state.account.clone_from(&account);
            state.mode = mode;
            first_miss
        };
        match &account {
            Some(account) => {
                info!(login = %account.login, ?mode, "Commits credit this GitHub user");
            }
            None if first_miss => warn!(
                "Aura's commits won't credit you on GitHub: your account is unknown. \
                 Add a GitHub token in the Integrations panel, or run `gh auth login`"
            ),
            None => {}
        }
        let hub = super::read(&self.cloud_hub)
            .as_ref()
            .and_then(std::sync::Weak::upgrade);
        if let Some(hub) = hub {
            hub.set_commit_user(account, mode);
            let bot = hub.bot_email().await;
            super::write(&self.credit).bot_email = bot;
        }
    }

    /// Hand credit to `hub` from now on: its machines' claims credit the
    /// user, and local agents author as its App's bot.
    pub fn attach_cloud_hub(self: &Arc<Self>, hub: &Arc<aura_engine_cloud::hub::CloudHub>) {
        *super::write(&self.cloud_hub) = Some(Arc::downgrade(hub));
        let state = super::read(&self.credit).clone();
        hub.set_commit_user(state.account, state.mode);
        let vault = super::vault_cloud::VaultDelivery(Arc::clone(&self.vault));
        hub.set_vault_deliveries(Arc::new(vault));
        // Cloud agents' integration calls run here, with the keys kept here.
        hub.set_integrations(Arc::new(super::cloud_tools::CloudIntegrations(Arc::clone(
            self,
        ))));
        let (service, hub) = (Arc::clone(self), Arc::clone(hub));
        tokio::spawn(async move {
            let bot = hub.bot_email().await;
            super::write(&service.credit).bot_email = bot;
        });
    }

    /// The credit for the local agent with `code`'s commits; `None` keeps
    /// git's own author (the user) and adds no trailer.
    #[must_use]
    pub fn local_credit(&self, code: Option<&str>) -> Option<CommitCredit> {
        let state = super::read(&self.credit).clone();
        // Without the bot, git's own author is the user already.
        state.bot_email.as_ref()?;
        let credit = CommitCredit::resolve(CreditInputs {
            code,
            bot_email: state.bot_email.as_deref(),
            user: state.account.as_ref(),
            mode: state.mode,
        });
        Some(credit).filter(|credit| !credit.is_empty())
    }

    /// Set what credit is resolved from, for tests.
    #[cfg(test)]
    pub(super) fn set_credit(
        &self,
        account: Option<GitHubAccount>,
        mode: CreditMode,
        bot_email: Option<&str>,
    ) {
        let mut state = super::write(&self.credit);
        state.account = account;
        state.mode = mode;
        state.bot_email = bot_email.map(str::to_string);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::service;
    use super::*;

    const BOT: &str = "361822694+cypher-asi-aura[bot]@users.noreply.github.com";

    fn user() -> GitHubAccount {
        GitHubAccount {
            login: "real-n3o".to_string(),
            id: 4242,
            name: Some("n3o".to_string()),
        }
    }

    #[test]
    fn a_local_agent_authors_as_the_bot_and_credits_the_user() {
        let service = service(Arc::default());
        service.set_credit(Some(user()), CreditMode::AgentAuthor, Some(BOT));
        let credit = service.local_credit(Some("RUS207")).expect("credit");
        assert_eq!(
            credit.author.unwrap().signature(),
            format!("RUS207 (aura) <{BOT}>")
        );
        assert_eq!(
            credit.co_authors[0].signature(),
            "n3o <4242+real-n3o@users.noreply.github.com>"
        );
    }

    #[test]
    fn without_the_bot_a_local_commit_is_as_before() {
        let service = service(Arc::default());
        service.set_credit(Some(user()), CreditMode::AgentAuthor, None);
        assert_eq!(service.local_credit(Some("RUS207")), None);
    }

    #[test]
    fn without_the_user_the_agent_still_authors_and_nothing_is_invented() {
        let service = service(Arc::default());
        service.set_credit(None, CreditMode::AgentAuthor, Some(BOT));
        let credit = service.local_credit(Some("RUS207")).expect("credit");
        assert!(credit.co_authors.is_empty());
    }

    #[tokio::test]
    async fn the_setting_flips_who_authors() {
        let service = service(Arc::default());
        let set = aura_ui::events::IntegrationAction::Configure {
            key: COMMIT_CREDIT.to_string(),
            value: "user-author".to_string(),
        };
        assert!(service.run("github", set).await.unwrap().0);
        service.refresh().await;
        assert_eq!(
            super::super::read(&service.credit).mode,
            CreditMode::UserAuthor
        );
    }
}
