//! `/github`: the user's link to Aura's GitHub App, checked, made,
//! protected or forgotten by the session (`UiEvent::Github`).
//!
//! Connect and protect are about the open channel's project repository
//! as the channels list names it; `/github protect` without a branch
//! protects the channel's queue target. Without an open channel the
//! session uses the active agent's project.

use crate::{
    app::{App, NotificationType},
    events::{ChannelSummary, GithubAction, UiEvent},
};

/// What `/github` takes.
pub(in crate::app) const GITHUB_USAGE: &str =
    "Usage: /github [status|connect|protect [branch]|disconnect]";

/// The action `/github <arg>` asks for, about `channel`'s repository.
pub(in crate::app) fn github_action(
    arg: &str,
    channel: Option<&ChannelSummary>,
) -> Result<GithubAction, &'static str> {
    let mut words = arg.split_whitespace();
    let verb = words.next().unwrap_or("status").to_lowercase();
    let rest: Vec<&str> = words.collect();
    let repo = channel
        .and_then(|channel| channel.project.as_ref())
        .and_then(|project| project.github.clone())
        .filter(|repo| !repo.trim().is_empty());
    let action = match (verb.as_str(), rest.as_slice()) {
        ("status", []) => GithubAction::Status { repo },
        ("connect", []) => GithubAction::Connect { repo },
        ("disconnect", []) => GithubAction::Disconnect,
        ("protect", []) => GithubAction::Protect {
            repo,
            branch: channel.and_then(queue_target),
        },
        ("protect", [branch]) => GithubAction::Protect {
            repo,
            branch: Some((*branch).to_string()),
        },
        _ => return Err(GITHUB_USAGE),
    };
    Ok(action)
}

/// The branch `channel`'s merge queue lands on, when known.
fn queue_target(channel: &ChannelSummary) -> Option<String> {
    channel
        .target
        .as_ref()
        .map(|target| target.branch.clone())
        .or_else(|| channel.target_branch.clone())
        .filter(|branch| !branch.trim().is_empty())
}

impl App {
    /// `/github [status|connect|protect [branch]|disconnect]`.
    pub(super) fn github_command(&mut self, arg: &str) {
        match github_action(arg, self.open_channel()) {
            Ok(action) => self.send_command_event(UiEvent::Github(action)),
            Err(usage) => self
                .notifications
                .show(Some((usage.to_string(), NotificationType::Warning))),
        }
    }
}
