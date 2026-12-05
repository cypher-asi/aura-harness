---
name: Two-letter account slug in the top-right header
overview: Replace the long account label in the top-right header (terminal header row and desktop title bar) with a two-letter slug placed after the model and thinking level, built from one shared mapping in aura-ui with a fallback for unknown accounts.
created_at: 2026-12-04T19:27:47Z
author: 0ff43f568973bdf3ab3a379cab6ce29f5e82fc31cb27c06dca84f515aaff75b5
model: claude/claude-opus-5-5
machine: aura-rus394-0ff4
todos:
- id: slug-module
  content: Add aura_ui::account_slug with the table, the fallback and table-driven unit tests
  status: pending
- id: header-spans
  content: 'Rework header_status_spans: dot, model, thinking, muted slug; extract serving_account'
  status: pending
- id: docs
  content: Update app_header doc comments and the STYLEGUIDE desktop top-bar paragraph
  status: pending
- id: terminal-tests
  content: Update sign_ins.rs and input_overlays.rs; add header order and colour tests
  status: pending
- id: desktop-test
  content: Add the desktop bar status test in shell/pointer/tests/window.rs
  status: pending
- id: checks
  content: Run fmt, clippy, check_file_size and the aura-ui, aura-ui-terminal and aura-desktop tests; fix fallout
  status: pending
- id: ship
  content: Write the changelog.d fragment and git_ship
  status: pending
---

# Two-letter account slug in the top-right header

Replace the long account label in the top-right header (terminal header row and desktop title bar) with a two-letter slug placed after the model and thinking level, built from one shared mapping in aura-ui with a fallback for unknown accounts.

## Todos

- [ ] Add aura_ui::account_slug with the table, the fallback and table-driven unit tests
- [ ] Rework header_status_spans: dot, model, thinking, muted slug; extract serving_account
- [ ] Update app_header doc comments and the STYLEGUIDE desktop top-bar paragraph
- [ ] Update sign_ins.rs and input_overlays.rs; add header order and colour tests
- [ ] Add the desktop bar status test in shell/pointer/tests/window.rs
- [ ] Run fmt, clippy, check_file_size and the aura-ui, aura-ui-terminal and aura-desktop tests; fix fallout
- [ ] Write the changelog.d fragment and git_ship

<!-- end of generated header: edit below -->

## How the header works today

Both front ends draw the top-right from one function: `header_status_spans` in `repos/aura-harness/crates/ui/aura-ui-terminal/src/renderer/app_header.rs`. The terminal draws it in its header row, left of the hamburger. The desktop takes the same spans in `update_bar` (`crates/surface/aura-desktop/src/shell/refresh.rs`) and paints them at the right end of its title bar (`tab_bar.rs`). So changing that one function changes both front ends, and they stay the same.

Today it shows the API dot and then the one sign-in serving the chat's model, in capitals: `● CLAUDE MAX 20X`, `● OPENROUTER`, `● alice (zOS)`, or `● local` when signed out. The model and thinking level are not in the header at all. They sit in the footer under the input (`YOLO · Opus 5.5 · auto`), drawn by `model_indicator_spans` and `thinking_indicator_spans` in the same file. The UI only receives plan labels as strings (`plans: Vec<String>`, for example `Claude Max 20x`, `Claude ×2`, `ChatGPT Pro`, `OpenRouter`), the zOS user name, and each model's provider id.

## Decisions

- **The header gains the model and thinking level.** The brief says the header must read model, thinking level, then slug. The header doesn't show the first two today, so they are added there, using the same spans and colours as the footer. The result is `● Sonnet 4.6 · auto · CM ☰`, or `● GATE · auto · CM` under Gate. The API dot stays first. The footer is left alone, so the model and thinking level appear in both places. The report will flag this, along with the easy alternative of dropping them from the footer.
- **The slug is muted.** That is the model's own secondary colour, so the slug is never louder than the model. Separators are ` · ` in `faint`, as in the footer.
- **There is one mapping, in `aura-ui`.** Both front ends already depend on `aura-ui`, it is renderer-agnostic, and the labels the UI receives are what it works on.
- **The full label stays out of the header but is still reachable.** Profile's "Linked plans" and Settings already list each plan's full name and the zOS user. No hover tooltip is added in this change, because it would mean new hover machinery in both the terminal header and the desktop bar. The report will name this as a possible follow-up.
- **This task's existing branch is reused.** The work goes on `aura/two-letter-account-slug-in-top-right-hea-rus394` and is shipped with `git_ship`.

## Slug table

Matching ignores case and drops a trailing account count (`×2`). The first entry whose words begin the label wins, so the more specific entries come first.

| Account | Label the UI sees | Slug |
|---|---|---|
| Claude Max (5x, 20x) | `Claude Max 20x` | `CM` |
| Claude Pro | `Claude Pro` | `CP` |
| Claude Team | `Claude Team` | `CT` |
| Claude Enterprise | `Claude Enterprise` | `CE` |
| Claude, tier unknown or mixed | `Claude`, `Claude ×2` | `CL` |
| ChatGPT, any tier | `ChatGPT Pro`, `ChatGPT Plus` | `CG` |
| OpenRouter | `OpenRouter` | `OR` |
| zOS sign-in | user name, provider `zos` | `ZO` |
| Signed out | none | `LO` |

ChatGPT gets a single slug because its tiers Plus and Pro share an initial. The fallback for an unknown label uses only ASCII letters and digits, in upper case. A label of two or more words gives the initials of its first two words (`Gemini Advanced` gives `GA`). A single word gives its first two characters (`Mistral` gives `MI`), padded with `?` if the word has only one. A label with nothing usable gives `??` (`UNKNOWN_SLUG`).

## Changes

- Add a new module `crates/ui/aura-ui/src/account_slug.rs`, registered with `pub mod account_slug;` in `lib.rs`. It holds `pub fn account_slug(label: &str) -> String`, `pub const UNKNOWN_SLUG`, the private table and the fallback. Its unit tests are table-driven and cover every row above, case, the `×N` suffix, and each fallback branch (two words, one word, one character, symbols only, empty).
- Rework `header_status_spans` in `app_header.rs`. It keeps the db-sync line and its separator first, then the dot. After the dot it joins the non-empty parts with ` · `: the model (`model_indicator_spans`), the thinking level (`thinking_indicator_spans`), and the slug in `muted`. Before the model is known, the header is just `● CM`.
- Split the "which sign-in serves the model" logic out into a small `serving_account(app) -> &str`, so both functions stay well under 50 lines. It returns `zOS` for the zOS sign-in, the plan's label for a plan, or `local`. It picks the account the same way the header does today: by `current_provider` (Gate's route included), falling back to the first sign-in.
- Update the doc comments in `app_header.rs` and the desktop paragraph in `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around line 1639) to describe "the model, its thinking level and the account's two-letter slug" instead of "the sign-in status".

## Tests

- In `crates/ui/aura-ui-terminal/src/renderer/tests/sign_ins.rs`, rewrite the header expectations. A zOS user gives `● qwen3:4b · auto · ZO ☰`, with no `alice` and no `zOS` on the row. A Claude plan gives `· CM ☰`, with no `CLAUDE MAX` or `Claude Max`. The serving-model test steps through `OR`, `CM` and `ZO`. Gate gives `● GATE · auto · CM ☰`. The db-offline test expects `{line} · ● qwen3:4b · auto · ZO ☰`.
- Add a layout test there. With a pinned thinking level (`high`), it checks that the model, the thinking level and the slug appear in that order at the header's right end. It also calls `header_status_spans` directly and checks that the slug span is `muted` and no brighter than the model span.
- In `crates/ui/aura-ui-terminal/src/renderer/tests/input_overlays.rs`, rename and update `test_header_shows_local_and_model_moves_to_the_footer` to expect `● qwen3:4b · auto · LO ☰`. Its footer and box assertions stay.
- In `crates/surface/aura-desktop/src/shell/pointer/tests/window.rs`, add a test that sends `SetModels` with a Claude model (provider `claude`) and the plan `Claude Max 20x`. After a draw it checks that `stage.shell.bar.status()` reads `● Sonnet 4.6 · auto · CM` and has no `CLAUDE MAX`.
- Run the full `aura-ui-terminal` and `aura-desktop` suites. Any test that counted the model label once on screen now sees it twice, and gets fixed by scoping it to the footer row.

## Checks and shipping

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-ui`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`

Then write `repos/aura-harness/changelog.d/two-letter-account-slug-in-top-right-hea-rus394.md` with a `##### Changed` entry, and call `git_ship`. No dependencies change, so hakari is not needed. The desktop's look can't be checked by eye on this machine; the report will say so and rely on the `bar.status()` test and the terminal row tests.
