//! Who gets credit for a commit aura makes: the agent as its author and
//! the user as a co-author (`Co-authored-by:`), or the other way round.
//!
//! [`CommitCredit::resolve`] turns what is known (the agent's code, the
//! GitHub App bot's identity, the user's GitHub account, the user's
//! [`CreditMode`]) into the [`CommitCredit`] a commit is made with:
//! [`CommitCredit::author`] sets `GIT_AUTHOR_NAME`/`GIT_AUTHOR_EMAIL`
//! when known, and [`CommitCredit::message`] adds the trailers.
//!
//! ## Invariants
//!
//! - No email is ever made up: an author or co-author is only set from a
//!   known GitHub account (the user's `<id>+<login>@users.noreply…` or
//!   the bot's). When one is unknown, that part is left as git would
//!   have it ([`CommitCredit::missing`] says what is missing).
//! - A trailer already in the message (any case, any spacing) is not
//!   added again, and the author is never also a co-author.

use serde::{Deserialize, Serialize};

/// A name and email as git records them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitPerson {
    /// Name (`RUS207 (aura)`, `n3o`)
    pub name: String,
    /// Email, linked to a GitHub account
    pub email: String,
}

impl GitPerson {
    /// `Name <email>`, as in a trailer.
    #[must_use]
    pub fn signature(&self) -> String {
        format!("{} <{}>", self.name, self.email)
    }
}

/// A GitHub account, from `GET /user` or `gh api user`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubAccount {
    /// Login (`real-n3o`)
    pub login: String,
    /// Numeric id
    pub id: u64,
    /// Display name, when set
    #[serde(default)]
    pub name: Option<String>,
}

impl GitHubAccount {
    /// The account's noreply email, `<id>+<login>@users.noreply.github.com`.
    /// GitHub always counts it as the account's verified email.
    #[must_use]
    pub fn noreply_email(&self) -> String {
        format!("{}+{}@users.noreply.github.com", self.id, self.login)
    }

    /// As git records it: its display name (else login) and noreply email.
    #[must_use]
    pub fn person(&self) -> GitPerson {
        GitPerson {
            name: self
                .name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| self.login.clone()),
            email: self.noreply_email(),
        }
    }
}

/// Who is the author and who the co-author.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CreditMode {
    /// The agent authors, the user co-authors (the default)
    #[default]
    AgentAuthor,
    /// The user authors, the agent co-authors
    UserAuthor,
    /// The agent authors; no co-author trailer
    NoTrailer,
}

impl CreditMode {
    /// The setting's values, as the GitHub integration's choice takes them.
    pub const CHOICES: [&'static str; 3] = ["agent-author", "user-author", "no-trailer"];

    /// The mode a setting names; the default for anything else.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "user-author" => Self::UserAuthor,
            "no-trailer" => Self::NoTrailer,
            _ => Self::AgentAuthor,
        }
    }
}

/// What resolving credit for one agent starts from.
#[derive(Debug, Clone, Copy)]
pub struct CreditInputs<'a> {
    /// The agent's code (`RUS207`), when it has one
    pub code: Option<&'a str>,
    /// The GitHub App bot's noreply email, when the hub knows the bot
    pub bot_email: Option<&'a str>,
    /// The user's GitHub account, when known
    pub user: Option<&'a GitHubAccount>,
    /// The user's choice
    pub mode: CreditMode,
}

/// The author and co-authors of a commit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitCredit {
    /// The author, when it differs from git's own config
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<GitPerson>,
    /// Each gets a `Co-authored-by:` trailer
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub co_authors: Vec<GitPerson>,
}

impl CommitCredit {
    /// The credit `inputs` give. The agent is `<CODE> (aura)` with the
    /// bot's email; the user is their account's name and noreply email.
    #[must_use]
    pub fn resolve(inputs: CreditInputs<'_>) -> Self {
        let agent = inputs.bot_email.map(|email| GitPerson {
            name: format!("{} (aura)", inputs.code.unwrap_or("aura")),
            email: email.to_string(),
        });
        let user = inputs.user.map(GitHubAccount::person);
        let (author, co_author) = match inputs.mode {
            CreditMode::AgentAuthor => (agent, user),
            CreditMode::NoTrailer => (agent, None),
            CreditMode::UserAuthor if user.is_some() => (user, agent),
            // Without the user's account, the agent authors as by default.
            CreditMode::UserAuthor => (agent, None),
        };
        let mut credit = Self {
            author,
            co_authors: Vec::new(),
        };
        if let Some(co_author) = co_author {
            credit.add_co_author(co_author);
        }
        credit
    }

    /// Add `person` as a co-author, unless they are already one or are
    /// the author (by email, any case).
    pub fn add_co_author(&mut self, person: GitPerson) {
        let same = |other: &GitPerson| other.email.eq_ignore_ascii_case(&person.email);
        if self.author.as_ref().is_some_and(same) || self.co_authors.iter().any(same) {
            return;
        }
        self.co_authors.push(person);
    }

    /// Whether it changes nothing about a commit.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.author.is_none() && self.co_authors.is_empty()
    }

    /// `message` with a `Co-authored-by:` trailer for each co-author it
    /// doesn't already name, after a blank line.
    #[must_use]
    pub fn message(&self, message: &str) -> String {
        let has = |person: &GitPerson| {
            let email = person.email.to_ascii_lowercase();
            message.lines().any(|line| {
                let line = line.trim().to_ascii_lowercase();
                line.strip_prefix("co-authored-by:")
                    .is_some_and(|rest| rest.contains(&format!("<{email}>")))
            })
        };
        let missing: Vec<String> = self
            .co_authors
            .iter()
            .filter(|person| !has(person))
            .map(|person| format!("Co-authored-by: {}", person.signature()))
            .collect();
        if missing.is_empty() {
            return message.to_string();
        }
        let body = message.trim_end();
        let ends_in_trailers = body
            .rsplit_once("\n\n")
            .is_some_and(|(_, last)| last.lines().all(is_trailer_line));
        let gap = if ends_in_trailers { "\n" } else { "\n\n" };
        format!("{body}{gap}{}\n", missing.join("\n"))
    }

    /// What `inputs` lack for full credit, as the setting or command that
    /// supplies it; empty when nothing is missing.
    #[must_use]
    pub fn missing(inputs: CreditInputs<'_>) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if inputs.user.is_none() && inputs.mode != CreditMode::NoTrailer {
            missing.push(
                "the user's GitHub account (a GitHub token in the Integrations panel, \
                 or `gh auth login`)",
            );
        }
        if inputs.bot_email.is_none() {
            missing.push("the GitHub App's bot (AURA_GITHUB_APP_ID and its key)");
        }
        missing
    }
}

/// Whether `line` looks like a git trailer (`Key: value`).
fn is_trailer_line(line: &str) -> bool {
    line.split_once(": ").is_some_and(|(key, _)| {
        !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

#[cfg(test)]
mod tests;
