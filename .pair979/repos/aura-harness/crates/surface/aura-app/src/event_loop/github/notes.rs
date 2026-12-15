//! What `/github` says in the chat. Links are written out whole: the
//! chat makes them clickable.

use super::api::AskError;
use super::poll::Waited;
use aura_engine_cloud::github::RepoRef;
use aura_hub_client::github::{codes, ConnectStart, Connections, Protection};
use aura_hub_client::HubApiError;

/// The most repositories `/github status` lists.
pub(super) const LISTED: usize = 20;

/// Said when the action needs a repository and none was found.
/// What `/github connect` adds once it renewed the user's cloud hub's
/// access, so the hub pushes too.
pub(super) const CLOUD_HUB_RENEWED: &str = "Renewed your cloud hub's access too: it gets \
     GitHub tokens through Aura from its next push.";

pub(super) const NO_REPO: &str = "No GitHub repository here: open a channel whose project's \
     origin is on github.com, or switch to an agent in such a project.";

/// The links `/github connect` sends the user to.
pub(super) fn connect_links(start: &ConnectStart) -> String {
    format!(
        "Connect GitHub: open {} to install the Aura app on your repositories. \
         Already installed? Open {}.",
        start.install_url, start.authorize_url
    )
}

/// Where the App is installed on more repositories.
fn install_url(connections: &Connections) -> String {
    format!(
        "https://github.com/apps/{}/installations/new",
        connections.app.slug
    )
}

/// `N repositories`.
fn repositories(count: usize) -> String {
    if count == 1 {
        "1 repository".to_string()
    } else {
        format!("{count} repositories")
    }
}

/// Whether `repo` is reached, for the chat.
fn repo_line(connections: &Connections, repo: &RepoRef) -> String {
    let name = repo.full_name();
    if connections.repo(&name).is_some() {
        format!(
            "{name} is connected; `/github protect` makes main land only through the merge queue."
        )
    } else {
        format!(
            "The Aura app isn't installed on {name}: install it at {}.",
            install_url(connections)
        )
    }
}

/// What the chat says once waiting for a connect ended, about `repo`.
pub(super) fn after_connect(waited: &Waited, repo: Option<&RepoRef>) -> Vec<String> {
    match waited {
        Waited::Linked(connections) => {
            let login = connections
                .account
                .as_ref()
                .map_or("", |account| account.login.as_str());
            let mut lines = vec![format!(
                "Connected GitHub @{login}: {}",
                repositories(connections.repos.len())
            )];
            lines.extend(repo.map(|repo| repo_line(connections, repo)));
            lines
        }
        Waited::Expired => vec![
            "The GitHub connect links expired before GitHub was connected; \
             run `/github connect` again."
                .to_string(),
        ],
        Waited::Stopped(error) => vec![ask_error(error, "connect")],
    }
}

/// `/github status`: the link, what it reaches, and `repo`.
pub(super) fn status(connections: &Connections, repo: Option<&RepoRef>) -> String {
    let Some(account) = &connections.account else {
        return "GitHub isn't connected to Aura: `/github connect` links your account.".to_string();
    };
    let mut lines = vec![format!(
        "GitHub @{}: {}",
        account.login,
        repositories(connections.repos.len())
    )];
    for repo in connections.repos.iter().take(LISTED) {
        lines.push(format!("  {} ({})", repo.full_name, repo.permission));
    }
    if connections.repos.len() > LISTED {
        lines.push(format!("  … and {} more", connections.repos.len() - LISTED));
    }
    if let Some(repo) = repo {
        lines.push(repo_line(connections, repo));
    }
    lines.join("\n")
}

/// `/github protect` done.
pub(super) fn protected(protection: &Protection, repo: &RepoRef, branch: &str) -> String {
    format!(
        "{branch} of {repo} now lands only through the merge queue (ruleset {})",
        protection.url
    )
}

/// `/github protect` refused.
pub(super) fn protect_refused(error: &AskError, repo: &RepoRef, branch: &str) -> String {
    let AskError::Api(HubApiError::Refused {
        code,
        message,
        detail,
        ..
    }) = error
    else {
        return ask_error(error, "protect");
    };
    match code.as_str() {
        codes::MANUAL_STEP => {
            let url = detail["url"].as_str().unwrap_or_default();
            format!("To protect {branch} of {repo}, one step is left: {message} {url}")
        }
        codes::NO_ACCESS => format!("Only an admin of {repo} can protect it."),
        codes::NOT_INSTALLED => match detail["install_url"].as_str() {
            Some(url) => format!("The Aura app isn't installed on {repo}: install it at {url}."),
            None => format!("The Aura app isn't installed on {repo}."),
        },
        _ => ask_error(error, "protect"),
    }
}

/// Why `/github <what>` wasn't done.
pub(super) fn ask_error(error: &AskError, what: &str) -> String {
    match error {
        AskError::SignedOut => format!("Sign in to Aura (aura login) to /github {what}."),
        AskError::DeviceOnly => format!(
            "This cloud hub has no Aura sign-in: run /github {what} from a signed-in device."
        ),
        AskError::Api(HubApiError::Refused { code, .. }) if code == codes::NOT_CONNECTED => {
            "GitHub isn't connected to Aura: run /github connect first.".to_string()
        }
        AskError::Api(HubApiError::Refused { code, .. }) if code == codes::UNAVAILABLE => {
            "aura-api has no GitHub App set up, so GitHub can't be connected yet.".to_string()
        }
        AskError::Api(error) => format!("GitHub {what} failed: {error}"),
    }
}
