//! The commit credit a cloud machine is told: the agent (`<CODE> (aura)`,
//! the GitHub App bot's email) as author and the user (their GitHub
//! noreply email) as co-author, or as the user chose
//! ([`CreditMode`]). The hub learns the user's account and choice from
//! the app ([`CloudHub::set_commit_user`]); a machine never looks them
//! up, since its GitHub token is the App's, which can't read the user.
//!
//! A machine is told twice: in its claim's git settings when it has them
//! ([`CloudHub::add_commit_credit`]), and with every turn
//! ([`CloudHub::turn_credit`]). A managed machine has no git settings in
//! its claim, so the turn is the only way it learns the credit; without
//! it the agent's commits have no author git accepts.

use super::CloudHub;
use crate::github::BotIdentity;
use aura_core_protocol::cloud::GitClaim;
use aura_core_types::commit_credit::{CommitCredit, CreditInputs, CreditMode, GitHubAccount};
use tracing::warn;

/// The user's GitHub account and how they want credit given.
#[derive(Debug, Clone, Default)]
pub(crate) struct CommitUser {
    pub(crate) account: Option<GitHubAccount>,
    pub(crate) mode: CreditMode,
}

impl CloudHub {
    /// Credit machines' commits to `account` as `mode` says, from the
    /// next placement or reconnect on; `None` when the user's GitHub
    /// account is unknown (commits are then the bot's alone).
    pub fn set_commit_user(&self, account: Option<GitHubAccount>, mode: CreditMode) {
        *self.commit_user.lock() = CommitUser { account, mode };
    }

    /// The GitHub App bot's noreply email, when the App is set and its
    /// bot could be looked up: what a local agent's commits are authored
    /// as too.
    pub async fn bot_email(&self) -> Option<String> {
        self.repo_sync()
            .identity()
            .await
            .and_then(|identity| identity.account_id.map(|_| identity.email()))
    }

    /// The credit for the commits `agent` (hex) makes in its next turn,
    /// as a local agent's are credited: the bot's email only when its
    /// account is known, and nothing without the bot.
    pub(super) async fn turn_credit(&self, agent: &str) -> Option<CommitCredit> {
        let code = self
            .placements
            .lock()
            .agents
            .get(agent)
            .and_then(|placed| placed.code.clone());
        let identity = self
            .repo_sync()
            .identity()
            .await
            .filter(|identity| identity.account_id.is_some())?;
        self.commit_credit(code.as_deref(), Some(&identity))
    }

    /// The credit for the agent with `code` committing as `identity`.
    pub(super) fn commit_credit(
        &self,
        code: Option<&str>,
        identity: Option<&BotIdentity>,
    ) -> Option<CommitCredit> {
        let user = self.commit_user.lock().clone();
        let bot_email = identity.map(BotIdentity::email);
        let inputs = CreditInputs {
            code,
            bot_email: bot_email.as_deref(),
            user: user.account.as_ref(),
            mode: user.mode,
        };
        let missing = CommitCredit::missing(inputs);
        if !missing.is_empty() {
            warn!(
                agent = code.unwrap_or("?"),
                missing = %missing.join("; "),
                "A cloud agent's commits won't credit both it and the user"
            );
        }
        Some(CommitCredit::resolve(inputs)).filter(|credit| !credit.is_empty())
    }

    /// Put the credit for `code` on `git`, when there is a claim.
    pub(super) fn add_commit_credit(
        &self,
        git: &mut Option<GitClaim>,
        code: Option<&str>,
        identity: Option<&BotIdentity>,
    ) {
        if let Some(git) = git.as_mut() {
            git.credit = self.commit_credit(code, identity);
        }
    }
}
