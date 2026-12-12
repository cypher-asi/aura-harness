---
name: Chat GitHub repo refs clickable
overview: Make `owner/repo` references (code span or prose), `owner/repo#N` and scheme-less `github.com/...` in chat messages clickable links to GitHub, in the terminal UI and the desktop app, without taking over workspace paths that happen to have two segments.
created_at: 2026-12-05T22:24:56Z
author: 4083d4f7203894d31a261dd4d7a8994e1d543bc7e3c17cedeb43e6973a4abde8
model: claude/claude-opus-5-5
machine: aura-rus497-4083
todos:
- id: shape
  content: Add renderer/markdown/repo_refs.rs (repo, issue, github.com shapes, branch prefixes) and hook is_identifier
  status: pending
- id: app-link
  content: Add app/file_links/repo.rs (scheme, slug validation, open_repo_link) and is_folder in resolve.rs
  status: pending
- id: wire
  content: Wire identifier_link/new_link in inline.rs, follow_link and link_copy_text; update module docs
  status: pending
- id: tests-term
  content: Add repo_refs unit tests, links.rs, file_links/tests/repos.rs and chat_links click test
  status: pending
- id: tests-desktop
  content: Add desktop pointer test repo_links.rs
  status: pending
- id: ship
  content: Changelog entry, fmt, clippy, tests, check_file_size.sh, then git_ship
  status: pending
---

# Chat GitHub repo refs clickable

Make `owner/repo` references (code span or prose), `owner/repo#N` and scheme-less `github.com/...` in chat messages clickable links to GitHub, in the terminal UI and the desktop app, without taking over workspace paths that happen to have two segments.

## Todos

- [ ] Add renderer/markdown/repo_refs.rs (repo, issue, github.com shapes, branch prefixes) and hook is_identifier
- [ ] Add app/file_links/repo.rs (scheme, slug validation, open_repo_link) and is_folder in resolve.rs
- [ ] Wire identifier_link/new_link in inline.rs, follow_link and link_copy_text; update module docs
- [ ] Add repo_refs unit tests, links.rs, file_links/tests/repos.rs and chat_links click test
- [ ] Add desktop pointer test repo_links.rs
- [ ] Changelog entry, fmt, clippy, tests, check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

Chat text is parsed once in `crates/ui/aura-ui-terminal/src/renderer/markdown/inline.rs`, and both front ends use the result: the terminal draws it, and the desktop app paints the same `Linked` spans (`chat_view().doc`) and routes clicks through `App::open_chat_link`, which calls `App::follow_link` in `app/chat_links.rs`. So one change in the parser and in `follow_link` covers both UIs, and the desktop copies a link with `link_copy_text`.

A token like `cypher-asi/aura-billing` is already found as an identifier (`renderer/markdown/identifiers.rs`: `is_path`, two segments with a code-like one), so it is drawn as terminal text. But `file_path` refuses it because the last segment has no extension, so `Inline::file_link` makes no link, in prose or in a code span. Full `https://github.com/...` URLs are already links (`urls::bare_url`); a scheme-less `github.com/owner/repo` is not. All paths in the repo below are relative to `repos/aura-harness/`.

## What a repo reference links to

A new renderer module `renderer/markdown/repo_refs.rs` decides, by shape only (the chat never touches the disk while drawing), what a token links to. It is checked before `file_path`, and `Inline::file_link` becomes `identifier_link`: repo link first, else the file link as today.

- `github.com/owner/repo[/more]` (also `www.github.com/`), accepted by `is_path` and with no `:`, links straight to `https://` plus the token. It is checked first so `github.com/o/r/blob/main/a.rs` is not taken for a workspace file.
- `owner/repo#N` links straight to `https://github.com/owner/repo/issues/N`; GitHub redirects that to the PR when N is one, which is what GitHub's own autolinking does. `identifiers::is_identifier` gains this shape so it is found in prose (today `#` ends a path).
- `owner/repo` links to a new app scheme `aura-repo:owner/repo`, decided at click time (below). It must be read as a path by `is_path` (so it needs a code-like segment: `and/or`, `TCP/IP`, `facebook/react` stay unlinked, in prose and code spans alike), must not be a file per `file_path`, must be exactly two segments with a GitHub-valid owner (ASCII letters, digits, single inner hyphens, at most 39) and repo (letters, digits, `-`, `_`, at most 100, no `.`, so a name with a dot is left to the file links), and the owner must not be a common branch or remote prefix (`aura`, `feature`, `feat`, `fix`, `bugfix`, `hotfix`, `release`, `chore`, `docs`, `refactor`, `test`, `ci`, `wip`, `dev`, `origin`, `upstream`, `dependabot`, `renovate`, `claude`, `codex`, `copilot`, `cursor`), so `aura/x-rus401` and `feature/queue_ids` stay unlinked as the existing tests demand.

Repo links take the same terminal-text style as file links and get the chat's normal hover underline and hand pointer, since those are generic per link.

## What a click does

A new `app/file_links/repo.rs` holds `REPO_LINK_SCHEME`, `repo_link_url(slug)`, `repo_link_target(url)` (which re-validates the slug, because a markdown `[x](aura-repo:...)` reaches the same code), `github_url(slug)` and `App::open_repo_link`. `follow_link` gets a branch for it, `Inline::new_link` accepts it as openable, and `link_copy_text` returns the GitHub URL for it (right-click copies "the link").

`open_repo_link` resolves in the workspace first, using the quick tiers only so a click never waits for the file index:

1. Without a search root (`link_search_root` is `None`: no sandbox, or a cloud agent with no local project folder) it opens the GitHub URL.
2. `resolve::quick(root, slug)` finds a file (as written, or under a project of `repos/`): it is settled through `settle_file_link` exactly like a file link, so one opens and several offer the menu.
3. The slug is a folder at the root or under a project: a notice says `{slug} is a folder in this agent's workspace`, and nothing opens.
4. The owner segment is a folder there (`scripts/run-x` when `scripts/` exists): it is read as a workspace path and settles as `Found::Nothing`, giving today's "No file ... in this agent's workspace".
5. Otherwise `open_link(github_url(slug))`.

`resolve.rs` gains a small `is_folder(root, relative)` helper (root and each project of `repos/`) for steps 3 and 4.

These decisions go in the module doc of `app/file_links/repo.rs`, and short pointers to it are added to the docs of `file_links/mod.rs`, `chat_links.rs` and `inline.rs`. `inline.rs` is at 446 lines, so its change stays a few lines.

## Tests

- `renderer/markdown/repo_refs.rs` unit tests, table-driven: repo ref, issue ref and `github.com` token to URL; look-alikes left alone (`aura/x-rus1`, `feature/queue_ids`, `and/or`, `TCP/IP`, `RUS386/RUS387`, `-a/b-c`, `a/b/c-d`, `vercel/next.js` as a file, `my-app/Makefile` as a file).
- `renderer/markdown/tests/links.rs`: `linked(...)` shows `cypher-asi/aura-billing` in a code span and `cypher-asi/old-billing` in prose linking to `aura-repo:`, the `#12` and `github.com` forms linking to https, `src/lib.rs` still `aura-file:`, and nothing linked in a table cell.
- `app/file_links/tests/repos.rs` (new module in `tests/mod.rs`): `aura-repo:` round trip and rejection of bad slugs, copy text; with links held, a repo ref with no workspace match opens `https://github.com/cypher-asi/aura-billing` and shows no notice; a two-segment workspace file (`tools/run-all`, and under `repos/p/`) opens the file and opens no URL; a folder says so; an owner that is a folder says "No file"; no workspace opens GitHub.
- `renderer/tests/chat_links.rs`: clicking `cypher-asi/aura-billing` in a rendered assistant reply opens the GitHub URL.
- Desktop: a new `crates/surface/aura-desktop/src/shell/pointer/tests/repo_links.rs` (added to its `mod.rs`): the repo ref in a reply is a hand under the pointer and a click opens the GitHub URL.

## Shipping

Work on the current branch `aura/chat-github-repo-refs-clickable-rus497`, which is fresh off main. Add `changelog.d/chat-github-repo-refs-clickable-rus497.md` under `repos/aura-harness/`. From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal --lib`, the desktop pointer tests (`cargo test -p aura-desktop --lib pointer::tests`), and `bash scripts/check_file_size.sh`, then `git_ship`.
