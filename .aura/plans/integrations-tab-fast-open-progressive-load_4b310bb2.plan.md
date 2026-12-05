---
name: 'Integrations tab: fast open, progressive load'
overview: Show the Integrations list the moment the tab opens, built from what aura-app already holds in memory. Each integration's status check then runs in its own task, in parallel and under a time limit, and fills in its row as it finishes. The last results are cached between openings, and the network-bound refresh no longer holds up the panel.
created_at: 2026-12-04T15:30:14Z
author: f8792ee9ed1b70e1d0d7a478ef0ae5d064376fd4c85742d6f8bdd0d828ad3c37
model: claude/claude-opus-5-5
machine: aura-rus361-f879
todos:
- id: measure-before
  content: 'Scratch timing test: time to first/last SetIntegrations on the old code'
  status: pending
- id: engine-check
  content: Registry::check, Check, config_values; view on top; tests/it/check.rs
  status: pending
- id: ui-state
  content: IntegrationState::Checking, Waiting dot, no Disconnect while checking
  status: pending
- id: app-panel
  content: 'integrations/panel: cache with seq, send lock, panel_now, parallel check_all'
  status: pending
- id: app-act
  content: 'act -> answer: send list at once, then refresh_sending; refresh reuses checks'
  status: pending
- id: tests
  content: 'Panel tests: slow, timed-out and panicking sources don''t block; cache on reopen; UI tests'
  status: pending
- id: measure-after
  content: Re-run timing, delete scratch test; update docs/integrations.md and changelog.d
  status: pending
- id: checks-ship
  content: fmt, clippy, tests, check_file_size.sh; git_ship
  status: pending
---

# Integrations tab: fast open, progressive load

Show the Integrations list the moment the tab opens, built from what aura-app already holds in memory. Each integration's status check then runs in its own task, in parallel and under a time limit, and fills in its row as it finishes. The last results are cached between openings, and the network-bound refresh no longer holds up the panel.

## Todos

- [ ] Scratch timing test: time to first/last SetIntegrations on the old code
- [ ] Registry::check, Check, config_values; view on top; tests/it/check.rs
- [ ] IntegrationState::Checking, Waiting dot, no Disconnect while checking
- [ ] integrations/panel: cache with seq, send lock, panel_now, parallel check_all
- [ ] act -> answer: send list at once, then refresh_sending; refresh reuses checks
- [ ] Panel tests: slow, timed-out and panicking sources don't block; cache on reopen; UI tests
- [ ] Re-run timing, delete scratch test; update docs/integrations.md and changelog.d
- [ ] fmt, clippy, tests, check_file_size.sh; git_ship

<!-- end of generated header: edit below -->

## What makes the tab slow today

When the tab is shown, `App::show_integrations_app` sends `UiEvent::Integration { action: Refresh }`. `aura-app` handles it in `integrations::act` (`crates/surface/aura-app/src/integrations/ui.rs`), which runs two passes and only then sends `UiCommand::SetIntegrations`. Until that list arrives, the panel shows "Loading…".

1. `Integrations::refresh` (`integrations/mod.rs`) does the following steps one after another:
   - It calls `registry.status(id)` for all five integrations in turn. Each call reads the credential through `spawn_blocking`. GitHub's status also spawns `gh auth token`.
   - It reads the GitHub context and boxd's stored secret.
   - It calls `refresh_credit` (`credit.rs`). This is a network call: `GET /user` with the stored token, or `gh api user`. With a cloud hub attached, it also calls `hub.bot_email()`.
2. `Integrations::panel` then calls `Registry::views` (`aura-engine-integrations/src/registry.rs`). That runs every status again in turn, plus a `secrets.has` store read for each integration.

Measured on this machine, `gh auth token` takes 44 to 54 ms and runs twice per opening. `gh api user` takes 360 to 390 ms. Typical time to the first list is therefore about half a second, and most of it is the GitHub account lookup, which the panel never shows. Every step is capped at the 10 s registry timeout, so a slow network or a hung `gh` stacks up. In the worst case that is roughly 10 s for the status, 10 s for the account lookup and 10 s for the second status, about 30 s, before anything appears. Nothing is cached, so every opening pays this again.

The build will record exact before and after numbers. It will use a scratch timing test that is not committed. The test measures the time from a Refresh to the first `SetIntegrations` and to the last one, with the real built-ins and the real `gh`. It runs on the old code first.

## The engine side: one cheap check per integration

In `crates/engine/aura-engine-integrations/src/registry.rs`:

- Add `pub struct Check { pub status: Status, pub stored: bool }`, exported from `lib.rs`.
- Add `Registry::check(&self, id) -> Check`. It runs `status` and the stored-credential read concurrently (`tokio::join!`). The whole check is wrapped in the registry timeout, so a hung store read is bounded too. An error or a timeout becomes `Status::Misconfigured` with the reason.
- Add `Registry::config_values(&self, manifest)`, taken out of `view`. It reads settings from memory and does no IO.
- Rebuild `view` on top of `check` and `config_values`, so `views` keeps its current behavior.
- Add a test module `tests/it/check.rs`, registered in `tests/it/main.rs`. It checks that a hanging status ends at the timeout and that the stored flag is reported.

## The app side: list first, then fill in

Add a new module `crates/surface/aura-app/src/integrations/panel/` (`mod.rs` plus `tests.rs`). It holds the panel's state, which becomes a new field on `Integrations`:

- **Check cache.** Each integration's last `Check`, tagged with a sequence number taken when the check started. A result is stored only if it is newer than the one already kept. That way a slow, older check never overwrites a newer one. The cache lives as long as the process, so it carries over between openings. The startup `refresh` fills it, so even the first opening usually shows real states.
- **Send lock.** A `tokio::sync::Mutex<()>` held while a list is taken and sent. Lists therefore leave in the order they were taken, and an older snapshot can never land after a newer one.
- **`panel_now()`.** Builds the list with no IO. It uses each manifest, `config_values`, `access`, the notes, and the cached check when there is one. A row that has never been checked gets the new state `IntegrationState::Checking`, with the status "checking…" and `stored: false`.
- **`check_all(commands: Option<&Sender>)`.** Starts one `tokio::spawn(registry.check(id))` per integration and collects them with `FuturesUnordered` (`futures-util` is already a dependency of aura-app). After each result it updates the cache and, when there is a sender, sends `panel_now()` under the send lock. If a check task panics, its row gets `Misconfigured: "its check stopped"`. One slow, failing or panicking integration never holds up the others.

`act` in `ui.rs` becomes a thin wrapper that spawns `answer(service, commands, id, action)`. Tests can call `answer` directly. It works in this order:

1. Run the action, if there is one, and keep its note.
2. Send `panel_now()` at once. On a tab opening, this is the instant list. After an action, it shows the note's notice right away.
3. Run `refresh_sending(Some(&commands))`.

`refresh_sending` is the old `refresh` reordered:

1. Call `check_all`, which sends a list as each check ends.
2. Take the connected snapshot from the cache instead of a second round of status calls.
3. Read the GitHub token and boxd's stored flag, as today.
4. Run `refresh_credit` last. The panel has already filled in by then, so its network call holds nothing up.

`refresh()` keeps its signature as `refresh_sending(None)`. `Integrations::panel()` stays for the existing tests, as `check_all(None)` followed by `panel_now()`.

## The UI side: a quiet loading dot

- In `crates/ui/aura-ui/src/events/views/integrations.rs`, add `IntegrationState::Checking`, documented as "its status is being checked".
- In `crates/ui/aura-ui-terminal/src/renderer/agents/integrations.rs`, `state_dot` maps `Checking` to `StatusDot::Waiting`, a muted filled dot. It is quiet and looks different from connected, off, failed and busy. The desktop app paints through the same renderer, so it gets this too.
- In `crates/ui/aura-ui-terminal/src/app/context_menu/open.rs`, a row that is still checking and has no stored key does not offer Disconnect: `!matches!(state, NotConnected | Checking)`.
- The search and + header that RUS360 is adding is not touched.

## Tests

The app tests go in `integrations/panel/tests.rs`. They use fake integrations gated by a `tokio::sync::Notify`, so they need no sleeps:

- A gated, slow integration does not block the list. The first list arrives with every row, the slow one as `Checking`. Echo's checked row arrives while the slow one is still `Checking`. Opening the gate fills the slow row in.
- An integration that hangs past a short registry timeout (`with_timeout`) shows as `Failed`, and the other rows still fill in.
- An integration whose status panics shows as `Failed`, and the others still connect.
- On a second opening, the first list already carries the cached states, with no `Checking`.

The terminal tests:

- In `renderer/tests/integrations_panel.rs`, a `Checking` row draws the muted dot and the list is not "Loading…".
- In `app/tests/integrations.rs`, a checking row's menu has no Disconnect.

The existing tests in `integrations/tests.rs` keep passing unchanged.

## Docs, checks and shipping

- Update `docs/integrations.md`: the row states (add `Checking`), the wiring paragraph (the list goes out at once and each check fills in its row; checks are cached), and the registry table (`check`, `config_values`).
- Add `repos/aura-harness/changelog.d/<branch-tail>.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-engine-integrations -p aura-app -p aura-ui -p aura-ui-terminal -p aura-desktop` and `bash scripts/check_file_size.sh`.
- Ship with `git_ship`. If the queue warns of a conflict, for example in the terminal Integrations files next to RUS360's header work, pull main and resolve it.

## Decisions

- **Loading dot.** `Checking` uses the existing muted `StatusDot::Waiting` rather than adding a new dot style.
- **Time limit.** Checks keep the registry's own timeout (10 s by default) instead of a separate, shorter panel limit. Status and the store read share that one bound.
- **Credit refresh.** A tab opening still runs the full refresh in the background, including the GitHub account lookup for commit credit. This keeps today's behavior for people who run `gh auth login` outside aura, and the panel no longer waits for it.
- **One message type.** Progress goes through the existing `SetIntegrations` full list, sent once per finished check under the send lock. No per-row command is added, so the terminal and desktop front ends need no new wiring.
