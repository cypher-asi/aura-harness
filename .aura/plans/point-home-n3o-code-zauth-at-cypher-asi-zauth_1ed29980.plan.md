---
name: Point /home/n3o/code/zauth at cypher-asi/zauth
overview: zauth is the zero-id repo renamed on GitHub, so the fix is to repoint origin's URL to https://github.com/cypher-asi/zauth.git and fetch, leaving the checked-out branch and its uncommitted edits untouched.
created_at: 2026-12-07T18:37:22Z
author: bfc244df7fc2e95470beb7f06ac194ebd888bdda58cf6d75931545faefeeef5b
machine: local
todos:
- id: set-url
  content: 'Set origin URL of /home/n3o/code/zauth to https://github.com/cypher-asi/zauth.git (blocked: sandbox denies writes outside the workspace; user must run it)'
  status: cancelled
- id: fetch
  content: 'Fetch origin (no prune) and set origin/HEAD automatically (blocked: needs write access to the folder)'
  status: cancelled
- id: relate
  content: 'Check how local master e420030 relates to origin/main (blocked: origin/main not fetched into the folder)'
  status: cancelled
- id: main-branch
  content: 'Create local main tracking origin/main without checking it out (blocked: needs write access)'
  status: cancelled
- id: verify
  content: 'Verify remotes, config url, status and branches (blocked: nothing changed to verify; folder verified untouched)'
  status: cancelled
---

# Point /home/n3o/code/zauth at cypher-asi/zauth

zauth is the zero-id repo renamed on GitHub, so the fix is to repoint origin's URL to https://github.com/cypher-asi/zauth.git and fetch, leaving the checked-out branch and its uncommitted edits untouched.

## Todos

- [-] Set origin URL of /home/n3o/code/zauth to https://github.com/cypher-asi/zauth.git (blocked: sandbox denies writes outside the workspace; user must run it)
- [-] Fetch origin (no prune) and set origin/HEAD automatically (blocked: needs write access to the folder)
- [-] Check how local master e420030 relates to origin/main (blocked: origin/main not fetched into the folder)
- [-] Create local main tracking origin/main without checking it out (blocked: needs write access)
- [-] Verify remotes, config url, status and branches (blocked: nothing changed to verify; folder verified untouched)

<!-- end of generated header: edit below -->

## What I found

/home/n3o/code/zauth is a checkout of `https://github.com/cypher-asi/zero-id.git`, on local branch `master` at `e420030` ("docs: fix mermaid state diagram syntax and update test coverage"), the same commit as `origin/master`. It has two uncommitted edits, to `Cargo.toml` and `Cargo.lock`, and no untracked files or other local branches. In `.git/config`, origin has only `url` and `fetch` set. The push URL that `git remote -v` shows (`aura-blocked-push://use-git_ship/...`) comes from a `pushInsteadOf` rule outside this repo. That rule will rewrite the new URL in the same way, so I won't change it.

**It's the same repo, renamed.** `https://github.com/cypher-asi/zero-id` returns a 301 to `https://github.com/cypher-asi/zauth`. The API entry for `repos/cypher-asi/zero-id` points to repository id 1135517660, and that id is `cypher-asi/zauth` ("The auth service for zero-id."). The repo is public, so fetching needs no credential. `git ls-remote https://github.com/cypher-asi/zauth.git` already works from this machine.

Upstream has renamed its default branch. zauth's HEAD is `main` (`74fc51d`), and the only other branch is `feature/pq-auth-and-custody`. There's no `master` on the remote any more.

Channel creation reads the `url` key under `[remote "origin"]` in the repo's git config and turns it into a GitHub `owner/name` with `RepoSlug::from_remote_url` (`repos/aura-harness/crates/surface/aura-app/src/event_loop/channels/git_files.rs`, `github_repo` / `origin_slug`). The folder matches once that URL resolves to `cypher-asi/zauth`.

## The change

Every step only adds or updates refs and config. Nothing resets, checks out over, or deletes anything:

- Run `git -C /home/n3o/code/zauth remote set-url origin https://github.com/cypher-asi/zauth.git`.
- Run `git -C /home/n3o/code/zauth fetch origin` without `--prune`. The existing `origin/master` ref then stays as a record of the old tip.
- Run `git remote set-head origin --auto` so `origin/HEAD` points to `origin/main`.
- Check whether the local `master` (`e420030`) is already in `origin/main`'s history with `git merge-base --is-ancestor`, and record how far ahead or behind it is.
- Create a local `main` that tracks `origin/main` with `git branch --track main origin/main`. This only adds a ref; nothing is checked out.

## What stays as it is

`master` stays checked out, and the uncommitted `Cargo.toml` and `Cargo.lock` edits stay in the working tree. Switching to `main` would mean carrying those edits across about two branches' worth of changes to the same files. That risks a conflict and is the user's decision, so I'll leave it and report it as the one thing between this folder and zauth's `main`.

If the fetch fails for lack of a credential, I'll stop and say so. That's unlikely, because the repo is public.

## How I'll verify it

- Run `git remote -v` and check that origin is `https://github.com/cypher-asi/zauth.git`.
- Run `git config --get remote.origin.url`, which is the exact value channel creation reads.
- Run `git status -sb` and check that `master` and both modified files are unchanged.
- Run `git branch -vv --all` to confirm the new refs.

The report will cover the final remotes, the current branch and its state, where the local work is, and whether the folder now resolves to `cypher-asi/zauth`.
