---
name: Move CM to the input status line
overview: Remove the top-right status strip (desktop title bar and terminal header row) and show the account slug (CM), plus the warnings the strip's dot and database line carried, in the status line under the chat input, which every chat view (channel chat and a member's chat) shares.
created_at: 2026-12-05T00:42:32Z
author: 086b547ad77942bc498e025bc18dd60c4115a29ef992e8dd5f586e3388470ec7
model: claude/claude-opus-5-5
machine: aura-rus406-086b
todos:
- id: account-tristate
  content: Make Account::api_active Option<bool>, add App::api_down, keep api_active() semantics
  status: pending
- id: indicators
  content: Move footer indicators to hud/indicators.rs; add account slug part and API/db alert parts to footer_parts
  status: pending
- id: header
  content: Strip header_status_spans from app_header.rs, renderer/mod.rs and lib.rs; header keeps title and hamburger
  status: pending
- id: desktop-bar
  content: Remove the status from tab_bar (Model, Layout, quads, fit_runs) and update_bar; add Bar::labels test helper
  status: pending
- id: docs
  content: Update STYLEGUIDE footer bullet and desktop top-bar paragraph, account_slug and module docs
  status: pending
- id: terminal-tests
  content: Rewrite sign_ins.rs for the footer, add alert and member/channel chat tests, fix input_overlays and status_and_columns
  status: pending
- id: desktop-tests
  content: Update tab_bar tests and replace window.rs bar-status tests with footer and bar-label checks
  status: pending
- id: checks
  content: Run fmt, clippy, check_file_size and aura-ui, aura-ui-terminal, aura-desktop tests; fix fallout
  status: pending
- id: ship
  content: Write changelog.d/move-cm-to-the-input-status-line-rus406.md and git_ship
  status: pending
---

# Move CM to the input status line

Remove the top-right status strip (desktop title bar and terminal header row) and show the account slug (CM), plus the warnings the strip's dot and database line carried, in the status line under the chat input, which every chat view (channel chat and a member's chat) shares.

## Todos

- [ ] Make Account::api_active Option<bool>, add App::api_down, keep api_active() semantics
- [ ] Move footer indicators to hud/indicators.rs; add account slug part and API/db alert parts to footer_parts
- [ ] Strip header_status_spans from app_header.rs, renderer/mod.rs and lib.rs; header keeps title and hamburger
- [ ] Remove the status from tab_bar (Model, Layout, quads, fit_runs) and update_bar; add Bar::labels test helper
- [ ] Update STYLEGUIDE footer bullet and desktop top-bar paragraph, account_slug and module docs
- [ ] Rewrite sign_ins.rs for the footer, add alert and member/channel chat tests, fix input_overlays and status_and_columns
- [ ] Update tab_bar tests and replace window.rs bar-status tests with footer and bar-label checks
- [ ] Run fmt, clippy, check_file_size and aura-ui, aura-ui-terminal, aura-desktop tests; fix fallout
- [ ] Write changelog.d/move-cm-to-the-input-status-line-rus406.md and git_ship

<!-- end of generated header: edit below -->

## What CM is and where it comes from

CM is the two-letter **account slug** for "Claude Max", the sign-in serving the chat's current model. `aura_ui::account_slug` (`repos/aura-harness/crates/ui/aura-ui/src/account_slug.rs`) maps a plan label to its slug. `CP` is Claude Pro, `CT` Claude Team, `CE` Claude Enterprise, `CL` Claude with an unknown tier, `CG` ChatGPT, `OR` OpenRouter, `ZO` zOS, and `LO` means signed out. The label comes from `serving_account` in `crates/ui/aura-ui-terminal/src/renderer/app_header.rs`. That function looks at the provider of the current model (under Gate, the provider in its route label) and picks the matching sign-in. If no sign-in matches, it takes the first one, and if there are none it returns `local`. So the slug updates whenever `SetModels` changes the model or the plans.

## How the strip is drawn today

`header_status_spans` in `app_header.rs` builds one line: the database-offline warning when there is one, a dot, then `Opus 5.5 · high · CM`. The terminal draws it at the right of its header row (`render_header`). The desktop gets the same spans in `update_bar` (`crates/surface/aura-desktop/src/shell/refresh.rs`) and paints them as `Status` runs in the title bar (`tab_bar.rs`, `tab_bar/quads.rs`). The dot is `●` in `success` (the cyan the user sees) while the local HTTP API server is up. It is a red `○` until the server reports, or if it failed to start (`SetApiStatus`, `api_server.rs`).

The status line under the input is `render_footer` and `footer_parts` in `renderer/hud/mod.rs`. Its parts are the mode, approval, model and thinking level, then the stats, with the agent status, placement switch and context ring at the right. There is one footer for the whole chat column, so the channel chat and a member's chat (`app/apps/channel_member_chat.rs`) both draw it. The desktop paints it from the grid, so one change covers every view.

## Decisions

- **The whole strip goes, in both front ends.** The desktop's title bar strip is the terminal header row's right end, so both lose it. The terminal header keeps `AURA CLI` and the hamburger. The desktop bar keeps AURA, the tabs, the title and the window boxes, and the title gets the room the status used.
- **The slug sits after the thinking level:** `YOLO · Opus 5.5 · high · CM`. It is `muted` like the model, joined by the footer's `faint` ` · `. Like the thinking level, it shows only once the kernel has reported the model. Parts that don't fit drop from the right, so the stats go first, then the slug, then the thinking level.
- **The dot's meaning moves over as a warning, not a dot.** The status line already has `● Ready` for the agent, so a second dot would be confusing. A healthy API needs nothing on screen. When the API server has reported that it is down, the status line shows `API offline` in `error`. To avoid a false alarm before the first report, `Account::api_active` becomes `Option<bool>`. `api_active()` keeps its meaning, and a new `api_down()` is true only for a reported `false`.
- **The database-offline line moves too.** Without this it would vanish with the strip. It becomes a status-line part in `warning`.
- **Order of the alerts:** they come right after the slug and before the stats: `… · CM · API offline · Database offline, 3 changes waiting to sync · 96% cached …`.
- **The indicator functions move** to a new `renderer/hud/indicators.rs`, because only the footer uses them now. They are `approval_indicator_spans`, `model_indicator_spans`, `thinking_indicator_spans`, the new `account_indicator_spans`, `serving_account` and `current_provider`. `app_header.rs` keeps only `render_header` and `side_toggle`. To stay out of RUS405's way, nothing else in the header row's layout or the footer's spacing changes.
- **The work stays on the current branch,** `aura/move-cm-to-the-input-status-line-rus406`, which is already named for this task.

## Terminal changes (`crates/ui/aura-ui-terminal`)

- Add `src/renderer/hud/indicators.rs` with the moved functions and `account_indicator_spans(app, theme)`: empty until the model is known, else one `muted` span of `account_slug(serving_account(app))`. Add `alert_parts(app, theme)` for the db-sync line (`warning`) and `API offline` (`error`).
- In `hud/mod.rs`, `footer_parts` pushes the account part after thinking, then the alerts, then the stats. Update the module doc example and the `render_footer` doc.
- Cut `app_header.rs` down: delete `header_status_spans`, `HEADER_SEPARATOR` and `spans_width`. `render_header` draws the title across the row left of the toggle. Update the module doc.
- Remove `pub use app_header::header_status_spans` from `renderer/mod.rs` and its re-export from `lib.rs`.
- In `app/account.rs`, make `api_active: Option<bool>`. In `app/commands/mod.rs`, set `Some(active)`. In `app/session.rs`, `api_active()` returns `== Some(true)`, and add `api_down()`.
- In `STYLEGUIDE.md`, update the **Footer** bullet (around line 1403) to list the account slug and the two alerts. Rewrite the desktop top-bar paragraph (around line 1759) so the bar no longer carries model, thinking or account. Also update the module doc of `aura-ui/src/account_slug.rs` to say the slug is shown in the status line.

## Desktop changes (`crates/surface/aura-desktop`)

- In `tab_bar.rs`, remove `Model::status`, `Layout::status`, `Status`, `status()`, `fit_runs` and its test-only `Bar::status()`. The title's room runs to the hamburger. Update the module and field docs. Add a `#[cfg(test)] Bar::labels()` that returns the texts the bar writes (AURA, tab numbers, title), so a test can check what the bar shows.
- In `tab_bar/quads.rs`, delete `status_quads` and its call.
- In `shell/refresh.rs` `update_bar`, stop building the status. Drop any import or field that is now unused.
- In `tab_bar/tests.rs`, `border_tests.rs` and `overview_tests.rs`, remove the `status` field. Delete the status-only tests (`the_status_ends_just_before_the_hamburger…`, `runs_are_cut_by_columns_in_all`, the status half of `the_title_gives_way…`). Rework `boxes_follow_each_other…` so the title ends before the hamburger.

## Screen-level tests

- Rewrite `renderer/tests/sign_ins.rs` against the footer row instead of the header. One test checks that the header row has no dot, model or slug and still ends in `☰`. The zOS, plan, one-slug, serving-model (`OR`, `CM`, `ZO`), Gate (`GATE · auto · CM`) and local-model cases read the slug in the footer. The order test checks `Sonnet 4.6 · high · CM`. A buffer test checks that the `CM` cells are `muted`, the same colour as the model, with `faint` separators.
- Add alert tests to `sign_ins.rs`. The db line shows in `warning` after the slug and leaves when cleared. `API offline` shows in `error` after `SetApiStatus { active: false }`, and is absent before any report and while the API is active. Use a wide render, or hide the side column, so the footer has room.
- In `renderer/tests/input_overlays.rs`, rename `test_header_shows_model_thinking_and_local_slug…` to cover the footer reading `qwen3:4b · auto · LO` with the header holding no model. Keep its box and switch assertions.
- In `renderer/tests/status_and_columns.rs`, update `test_thinking_level_outlasts_the_stats_after_a_turn` for the slug: `ASK · qwen3:4b · auto · LO · 96% cached`, widening the render if needed so that `1 call` still drops.
- In `renderer/tests/channel_member_chat.rs`, add a test for the channel's chat and a member's chat (`worker_chat_app`). After `SetModels` on a Claude plan, the footer row reads `… · CM` in both views and row 0 has no `CM`.
- In `shell/pointer/tests/window.rs`, replace the two bar-status tests. After `SetModels` (Claude Sonnet 4.6, plan `Claude Max 20x`), `bar.labels()` has no dot, model or `CM`, the grid has no header row, and the grid's footer row in `stage.shell.text()` contains `Sonnet 4.6 · auto · CM`.

## Checks and shipping

Run these from `repos/aura-harness`, and fix any other tests that relied on the header strip or the exact footer text:

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-ui`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`

Then write `repos/aura-harness/changelog.d/move-cm-to-the-input-status-line-rus406.md` with a `##### Changed` entry and call `git_ship`. No dependencies change, so hakari is not needed. The desktop can't be checked by eye on this machine, so the report will rely on the grid-text and bar-label tests and say so.
