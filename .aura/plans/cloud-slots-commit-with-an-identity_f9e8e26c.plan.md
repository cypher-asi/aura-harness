---
name: Cloud slots commit with an identity
overview: A managed cloud node gets no git claim, so it has neither a commit credit nor a git identity and every commit fails with "Author identity unknown". The hub now sends the credit with each turn, and the git tools give git an identity when it has none.
created_at: 2026-12-20T04:28:23Z
author: e1fd3ff837038b34c00cf9686c4b5feb7b718df0b7f1aee158add6155747e2df
model: claude/claude-fable-5-2
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-7
todos:
- id: tools-identity
  content: Git tools give git an identity when it has none (aura-exec-tools) with tests
  status: pending
- id: wire-credit
  content: Add commit_credit to WorkspaceLocation and TurnAsk; hub fills it per turn, with tests
  status: pending
- id: node-credit
  content: Cloud node uses the turn's credit, with tests
  status: pending
- id: checks
  content: Changelog fragment, fmt, clippy, tests; commit and report the patch
  status: pending
---

# Cloud slots commit with an identity

A managed cloud node gets no git claim, so it has neither a commit credit nor a git identity and every commit fails with "Author identity unknown". The hub now sends the credit with each turn, and the git tools give git an identity when it has none.

## Todos

- [ ] Git tools give git an identity when it has none (aura-exec-tools) with tests
- [ ] Add commit_credit to WorkspaceLocation and TurnAsk; hub fills it per turn, with tests
- [ ] Cloud node uses the turn's credit, with tests
- [ ] Changelog fragment, fmt, clippy, tests; commit and report the patch

<!-- end of generated header: edit below -->

## Cause

Managed placement sends no `GitClaim` (`hub/place/managed.rs`, by design). The node reads the commit credit only from that claim and writes `~/.config/git/config` only for it, so on a managed slot `tool_config.commit_credit` is `None` and git has no `user.name`. `git_commit_credited` sets only `--author` and leaves the committer to git's config, so even a credited commit would fail there.

## Fix

- The hub sends the credit with every turn. `WorkspaceLocation` gets an optional `commit_credit`; `TurnAsk` carries it and `CloudHub::run_turn` fills it from the agent's code, the App bot's identity (only when its account id is known, as for local agents) and the user's choice. Older nodes ignore the field.
- A cloud node uses the turn's credit over the claim's (`WsContext`), in `start_chat_run`. Off the cloud the field is ignored.
- The git tools never fail for want of an identity. Before `commit` and `merge`, `git var GIT_COMMITTER_IDENT` says whether git has one; when it has none, the credit's author (else `aura-agent <aura-agent@localhost>`, the node's existing fallback) is set as author and committer through the environment. A configured identity is never overridden.

## Decisions

- The credit rides on the turn request, not the claim: aura-api builds a managed node's claim and the hub can't re-claim it; a turn field needs no aura-api change and follows a changed credit setting.
- On a machine without a git identity the committer is the commit's author (the agent with the bot's email). Local commits keep the user's git config as committer.
- No remote, credential or file under the machine's home is added; the ship path is another member's task.

## Tests

- `aura-exec-tools`: a repo whose `user.name` is empty commits and ships credited, and commits with the fallback when there is no credit; a configured identity stays the committer.
- `aura-engine-cloud`: a turn's request carries the placed agent's credit; none without the bot's account id.
- `aura-node`: a cloud node's run takes the request's credit; another node ignores it.
- `aura-core-protocol`: the field round-trips and is absent when unset.
