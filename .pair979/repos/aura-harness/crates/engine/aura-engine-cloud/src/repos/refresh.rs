//! A repository's rename, verified by its GitHub id before anything is
//! saved ([`RepoSync::refresh`]).
//!
//! ## Invariants
//!
//! - A pinned id is never replaced: a rename is accepted only when the
//!   App's token grant, scoped by that id, names the candidate.
//! - A repository with no pin yet (placed before pins were kept) gets one
//!   only from GitHub's own answers: the App's grant for the candidate
//!   reports its id, and GitHub must serve that same repository at the
//!   project's original name (its rename redirect). An id someone claims
//!   is only ever checked against those, never trusted.
//! - Nothing is saved, and the secret keeps its value, when any check fails.

use super::binding::{refused, validate};
use super::{RepoBinding, RepoSync, NOT_CONFIGURED};
use crate::error::CloudResult;
use crate::github::{RepoRef, RepoToken, RepoTokens};

impl RepoSync {
    /// Rotate `original`'s secret to a token for `candidate`, once GitHub
    /// confirms `candidate` is the repository `original` names, and record
    /// it as its name. `claimed_id`, from an agent or the user, must be the
    /// id GitHub reports; it is never needed and never trusted alone.
    ///
    /// # Errors
    /// A claimed id that differs from the pinned or reported one, a
    /// candidate the App can't reach, a project whose original name GitHub
    /// serves as another repository, token delivery, or persistence.
    pub async fn refresh(
        &self,
        original: &RepoRef,
        candidate: &RepoRef,
        claimed_id: Option<u64>,
    ) -> CloudResult<RepoBinding> {
        validate(candidate)?;
        let gate = self.gate(original);
        let _one = gate.lock().await;
        let tokens = self
            .tokens
            .as_ref()
            .ok_or_else(|| refused(&NOT_CONFIGURED))?;
        let pinned = self.bindings.get(original).await?;
        let first = pinned.is_none();
        let (previous, token) = match pinned {
            Some(pinned) => renamed_pin(tokens.as_ref(), pinned, candidate, claimed_id).await?,
            None => first_pin(tokens.as_ref(), original, candidate, claimed_id).await?,
        };
        let binding = previous.renamed(token.canonical);
        self.bindings.save(original, &binding, first).await?;
        self.set(original, &token.token, Some(token.expires_at_ms))
            .await?;
        self.note(original, None, None, true);
        Ok(binding)
    }
}

/// A token for `candidate` scoped by `pinned`'s id. The grant names the
/// repository GitHub scoped it to, which must be the candidate.
async fn renamed_pin(
    tokens: &dyn RepoTokens,
    pinned: RepoBinding,
    candidate: &RepoRef,
    claimed_id: Option<u64>,
) -> CloudResult<(RepoBinding, RepoToken)> {
    if claimed_id.is_some_and(|id| id != pinned.id) {
        return Err(refused(&format!(
            "repository ID {} is not the verified one",
            claimed_id.unwrap_or_default()
        )));
    }
    let token = tokens
        .mint_id(candidate, pinned.id)
        .await
        .map_err(|e| refused(&e))?;
    if token.repository_id != pinned.id {
        return Err(refused(&"token scope differs from pinned repository"));
    }
    Ok((pinned, token))
}

/// The first pin of `original`, from GitHub's own answers: the App's grant
/// for `candidate` reports its id, and GitHub serves that same repository
/// at `original`. Without the second check, a member could pin its project
/// to any repository the App can reach.
async fn first_pin(
    tokens: &dyn RepoTokens,
    original: &RepoRef,
    candidate: &RepoRef,
    claimed_id: Option<u64>,
) -> CloudResult<(RepoBinding, RepoToken)> {
    let token = tokens.mint(candidate).await.map_err(|e| refused(&e))?;
    if token.repository_id == 0 {
        return Err(refused(&"GitHub reported no repository ID"));
    }
    if claimed_id.is_some_and(|id| id != token.repository_id) {
        return Err(refused(&format!(
            "repository ID {} is not {candidate}'s",
            claimed_id.unwrap_or_default()
        )));
    }
    let served = tokens.identify(original, &token).await.map_err(|e| {
        refused(&format!(
            "GitHub can't confirm {original} became {candidate}: {e}"
        ))
    })?;
    if served.id != token.repository_id {
        return Err(refused(&format!(
            "{original} is not the repository {candidate} is"
        )));
    }
    let pin = RepoBinding {
        id: token.repository_id,
        canonical: original.clone(),
        aliases: Vec::new(),
    };
    Ok((pin, token))
}
