---
name: Mono-repo steps 3-5
overview: 'Finish the mono-repo work RUS202 started, in three small PRs: per-project changelog fragments (harness and gateway) with the duplicate check for both; the harness''s AURA_GATEWAY_URL/JWT with the old AURA_ROUTER_* names kept as aliases; and splitting the gateway''s eight files over 500 lines so its size exemption can go. Each PR keeps scripts/queue-check.sh green for both projects and carries its own fragments.'
created_at: 2026-11-29T06:26:12Z
author: 6d00d1a1b2ac94f72d6344359aa941e8438c07275f6a08083424c82b71a03a31
model: claude/claude-opus-5-5
machine: aura-rus206-6d00
todos:
- id: coord
  content: Tell RUS202 I'm taking steps 3-5 from main; ask RUS207 about the prompt sentence
  status: pending
- id: pr1-core
  content: 'PR1: Project (harness/gateway) in changelog.rs; guard, aura changelog --project, repo test both'
  status: pending
- id: pr1-ship
  content: 'PR1: gateway-side fragment check test, READMEs, monorepo.md; fragments; ship'
  status: pending
- id: pr2
  content: 'PR2: gateway_env helper (new name first, old alias); all readers, messages, machine_env, docs; tests; ship'
  status: pending
- id: pr3
  content: 'PR3: split the gateway''s files over 500 lines as pure moves; drop size exemption; fix trivial warnings; ship'
  status: pending
- id: report
  content: Report each PR and merge commit to COO2
  status: pending
---

# Mono-repo steps 3-5

Finish the mono-repo work RUS202 started, in three small PRs: per-project changelog fragments (harness and gateway) with the duplicate check for both; the harness's AURA_GATEWAY_URL/JWT with the old AURA_ROUTER_* names kept as aliases; and splitting the gateway's eight files over 500 lines so its size exemption can go. Each PR keeps scripts/queue-check.sh green for both projects and carries its own fragments.

## Todos

- [ ] Tell RUS202 I'm taking steps 3-5 from main; ask RUS207 about the prompt sentence
- [ ] PR1: Project (harness/gateway) in changelog.rs; guard, aura changelog --project, repo test both
- [ ] PR1: gateway-side fragment check test, READMEs, monorepo.md; fragments; ship
- [ ] PR2: gateway_env helper (new name first, old alias); all readers, messages, machine_env, docs; tests; ship
- [ ] PR3: split the gateway's files over 500 lines as pure moves; drop size exemption; fix trivial warnings; ship
- [ ] Report each PR and merge commit to COO2

<!-- end of generated header: edit below -->

## Where things stand

Steps 1 and 2 are on main: #184 added `scripts/queue-check.sh`, and #183 imported aura-router as `gateway/`, renamed to `aura-gateway-{core,auth,proxy,server}`. `gateway/changelog.d/README.md` and `gateway/CHANGELOG.md` exist, but nothing enforces them yet.

RUS202 left no branch with work on steps 3–5. Their only branch on origin is `aura/why-members-stall-rus202`, which is unrelated, so I start from main.

Each step ships as its own PR, in order. This machine pushes only `aura/channels-ui-polish-batch-rus206`, so each PR goes out from that branch after the previous one merges; I'll use `git_ship` if it's offered. Each PR must pass `bash scripts/queue-check.sh build` and `test`. Before each push I run both projects' checks by hand (`cargo test --workspace` at the root and `cargo test --manifest-path gateway/Cargo.toml --workspace`), plus fmt, clippy on the touched files and `scripts/check_file_size.sh`.

I won't touch the Render deploy, the aura-router repo or the repo name.

## PR 1: changelog fragments per project

Today every fragment rule is the harness's only. `FRAGMENT_DIR` is `changelog.d` and `CHANGELOG_FILE` is `CHANGELOG.md`, hard-coded in `aura-exec-merge-queue/src/changelog.rs`. The ship guard (`aura-exec-tools/src/git_tool/fragments.rs`), `aura changelog` (`aura-cli/src/changelog_commands.rs`) and the repo test `tests/it/changelog_fragments.rs` all read those two constants.

- **A `Project` in `changelog.rs`.** It holds a fragment dir and a changelog file: `Project::HARNESS` is (`changelog.d`, `CHANGELOG.md`) and `Project::GATEWAY` is (`gateway/changelog.d`, `gateway/CHANGELOG.md`), and `PROJECTS` lists both.
  - `Project::of_path(path)` says which project a changed path belongs to.
  - `is_fragment_path` checks a path against either project's folder.
  - The old constants stay as the harness's values so other callers don't break.
  - The parsing, assembly and duplicate check (#100's `check`/`duplicates`) don't change; they run once per project.
- **The ship guard.** `check_changelog` refuses a branch that edits a project's own `CHANGELOG.md` without deleting that project's fragments. It now names the folder the fragment should go in:
  - `gateway/changelog.d/<slug>.md` for a branch that only touches `gateway/`;
  - `changelog.d/<slug>.md` otherwise;
  - both, for a branch that changes both projects.
  - A release of one project, editing its changelog and deleting its own fragments, still goes through.
- **`aura changelog`** gets `--project harness|gateway`; without it, harness, as today.
  - `--check` with no `--project` checks both projects.
  - `--write` and the preview work on one project at a time, so a harness release never writes the gateway's changelog.
  - `added_times` reads the chosen project's folder.
- **Repo test.** `tests/it/changelog_fragments.rs` checks both projects. A duplicate in either fails the harness's test run, which runs for every harness change.
- **Gateway-only branches.** A gateway-only change runs only the gateway's checks, so it also gets a gateway-side check. I'll add `gateway/crates/core/tests/changelog.rs`, a small test that reads `gateway/CHANGELOG.md` and `gateway/changelog.d/` and fails on a fragment with no `### ` title or a title already under `[Unreleased]`. That is the same rule as #100, with no harness dependency. The two copies of the rule are tiny, and both have tests.
- **Docs.** I'll update `changelog.d/README.md`, `gateway/changelog.d/README.md` (a release runs `aura changelog --project gateway --write`) and `docs/monorepo.md`'s changelog bullets.
- **Agents' prompts.** The ship notes in agents' prompts (`<cloud_git>`, `FACTORY_RULES`) say "If the repo has a `changelog.d/` folder, write your changelog entry as a new file there". I'll add one sentence there: a change under `gateway/` writes to `gateway/changelog.d/`. Those prompt files belong to RUS207's area, so I'll tell RUS207 first.
- **Tests.**
  - Unit tests for `Project::of_path` and `is_fragment_path`.
  - The guard's listing table, extended: a gateway-only edit of `gateway/CHANGELOG.md` is refused, a gateway release goes through, and a harness edit next to a gateway fragment deletion is still refused.
  - `aura changelog --project gateway --check` on a temp repo.
  - The gateway test, against a temp folder through a small helper.
- **Fragments.** Harness, `changelog.d/<slug>.md`. Gateway, `gateway/changelog.d/<slug>.md`, for the new check.

## PR 2: `AURA_GATEWAY_*` with the old names as aliases (D5)

The harness reads `AURA_ROUTER_URL` in four places:
- `aura-model/src/anthropic/config.rs`, the default base URL;
- `provider_factory.rs`;
- `aura-node/src/node/services.rs`;
- `aura-node/src/gateway/{state,session}`, docs only, plus messages in `session/chat/idle.rs`.

It reads `AURA_ROUTER_JWT` in `aura-agent/src/session_bootstrap.rs` and `tests/it/common/auth.rs`, and names it in `aura-app/src/event_loop/auth.rs`'s summary and in `aura-engine-cloud/src/machine_env.rs`'s secret list.

- **One helper.** The new `aura-config` module `gateway_env.rs` has `GATEWAY_URL = ["AURA_GATEWAY_URL", "AURA_ROUTER_URL"]`, `GATEWAY_JWT = [...]`, and `fn gateway_var(names) -> Option<String>`. It returns the first one set and non-empty, so a new name wins over an old one.
  - Every reader above uses it.
  - aura-config is already a dependency of those crates; I'll check, and otherwise put it in the lowest crate they share.
- **Messages and docs** name the new variable and say the old one still works: `AURA_GATEWAY_URL is not configured`, the auth summary's source label, the `eval-live` script and workflow comments, and `docs/configuration.md`.
  - The CI secret stays `AURA_ROUTER_JWT`, because changing a secret's name is a repo-settings change. The workflow passes it as both env names.
- **Secrets.** `machine_env` refuses `AURA_GATEWAY_JWT` as well as `AURA_ROUTER_JWT`, so neither leaks into a cloud machine's env.
- **Unchanged:** the default URL `https://aura-router.onrender.com` (D5, until the Render switch) and the aura-node `gateway` module name (D6).
- **Tests.**
  - `gateway_var` precedence: the new name wins, the old name works alone, and empty counts as unset. I'll run these on a pure function over a lookup closure, so the tests don't touch the process env.
  - `provider_factory` and `anthropic/config` tests for both names.
  - `machine_env` refuses both.
- **Fragment.** Harness only.

## PR 3: split the gateway's files over 500 lines

These are the eight files, ranked by lines:

| File | Lines |
|---|---|
| `server/src/handlers/proxy.rs` | 2660 |
| `proxy/src/anthropic_compat.rs` | 2355 |
| `proxy/src/stream.rs` | 2209 |
| `proxy/src/billing.rs` | 1708 |
| `proxy/src/providers.rs` | 1183 |
| `proxy/src/image_gen.rs` | 733 |
| `server/src/handlers/image_gen.rs` | 648 |
| `proxy/src/google_compat.rs` | 623 |
| `server/src/handlers/generate_3d.rs` | 520 |

That's nine; I'll confirm the count against main when I start.

- **How to split.** Each becomes a module directory, `foo/mod.rs` plus one file per concern, with its tests in `foo/tests.rs`, as the harness rules ask. I only move code: no logic changes and no renames of public items. The public paths are re-exported from `mod.rs`, so callers don't change.
- **One PR or two.** One PR if the diff stays reviewable as pure moves. Otherwise two:
  - **3a:** the `proxy` crate.
  - **3b:** the `server` handlers, then dropping `':!:gateway/'` from `scripts/check_file_size.sh` and the exemption note.
- **The 5 build warnings.** I fix them in the same PR if they're trivial; if they need logic changes, they get their own PR.
- **Checks.**
  - The gateway's 154 tests stay green: `cargo test --manifest-path gateway/Cargo.toml --workspace`.
  - The size check passes with the exemption gone.
  - `cargo clippy --manifest-path gateway/Cargo.toml` shows no new warnings.
- **Fragments.** Gateway, the split. Harness, the size check now covering `gateway/`.

## Coordination

- RUS202: I'll tell them I'm taking steps 3–5 from main, and ask whether they have anything local.
- RUS207: the prompt sentence in PR 1, as above.
- Anyone the queue flags as overlapping: whoever is ahead lands first.
- I'll report each PR and merge commit to COO2.
