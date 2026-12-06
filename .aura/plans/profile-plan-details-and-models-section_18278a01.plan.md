---
name: Profile plan details and Models section
overview: Linked plans in Profile (and Settings › Account) show provider, tier, email, a masked token, link date and status, with rows to link another plan. The model defaults leave Profile and live only in Settings › Models, with unchanged behaviour and saved values.
created_at: 2026-12-05T00:59:44Z
author: a5c3ce82a33753e1cf2eb8c2d4c0663f4ddd1ddc9e679a9e0a50eaabe8810bb3
model: claude/claude-opus-5-5
machine: aura-rus419-a5c3
todos:
- id: core-auth
  content: Add token_tail field and fn to LinkedAccount in aura-core-auth, with tests
  status: pending
- id: auth-manager
  content: Set token_tail on link and refresh; add AuthSummary.links; aura-auth tests
  status: pending
- id: ui-view
  content: Add LinkedPlanView, LinkedPlanStatus, masked_token and SetModels.linked in aura-ui
  status: pending
- id: app-map
  content: Map summary links to LinkedPlanView in aura-app select.rs; options test
  status: pending
- id: literals
  content: Add linked/token_tail to every SetModels and LinkedAccount literal; desktop fixture and demo plan
  status: pending
- id: terminal-profile
  content: Split profile module; plan detail rows, Link rows, OpenModelSettings; share with Settings › Account
  status: pending
- id: terminal-models
  content: Drop model rows from Profile; add Route to Settings › Models; terminal and desktop tests
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE.md, module docs and add changelog fragment
  status: pending
- id: verify-ship
  content: fmt, clippy, crate tests, file-size check, then git_ship
  status: pending
---

# Profile plan details and Models section

Linked plans in Profile (and Settings › Account) show provider, tier, email, a masked token, link date and status, with rows to link another plan. The model defaults leave Profile and live only in Settings › Models, with unchanged behaviour and saved values.

## Todos

- [ ] Add token_tail field and fn to LinkedAccount in aura-core-auth, with tests
- [ ] Set token_tail on link and refresh; add AuthSummary.links; aura-auth tests
- [ ] Add LinkedPlanView, LinkedPlanStatus, masked_token and SetModels.linked in aura-ui
- [ ] Map summary links to LinkedPlanView in aura-app select.rs; options test
- [ ] Add linked/token_tail to every SetModels and LinkedAccount literal; desktop fixture and demo plan
- [ ] Split profile module; plan detail rows, Link rows, OpenModelSettings; share with Settings › Account
- [ ] Drop model rows from Profile; add Route to Settings › Models; terminal and desktop tests
- [ ] Update design-system.md, STYLEGUIDE.md, module docs and add changelog fragment
- [ ] fmt, clippy, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop window hosts the terminal UI's `App` per tab, so Profile and Settings exist once, in `crates/ui/aura-ui-terminal`: `src/app/profile.rs` (areas Overview, Plans, Activity) and `src/app/settings/` (Appearance, Models, Permissions, Notifications, Account, Keyboard). One change there covers both front ends.

Linked plans reach the UI only as badge labels: `AuthManager::summary()` (`crates/auth/aura-auth/src/manager/mod.rs`) builds `plan_names` (`Claude Max 20x`, `Claude ×2`), `aura-app`'s `ModelSelection::ui_command` (`model_selection/select.rs`) sends them in `UiCommand::SetModels::plans`, and Profile › Plans prints each as `<label>  linked`. The vault index already keeps, per link (`aura_core_auth::LinkedAccount`): provider, email (`label`), tier (`plan`), `created_at`, `status`, `plan_enabled`. Nothing about the token is kept outside the sealed token store.

Settings › Models already holds Model, Thinking and Plan fallback. The model defaults also sit in Profile › Plans under a "Model" heading (model, Gate's route, thinking). That copy is what moves.

## Storing what the details need

- Add `token_tail: Option<String>` to `LinkedAccount` (`crates/core/aura-core-auth/src/oauth.rs`), `#[serde(default, skip_serializing_if = "Option::is_none")]`, so old index files load with `None`. Add `pub fn token_tail(token: &str) -> Option<String>`: the last 4 characters (by `char`), and `None` for a token under 12 characters so a tail never gives away most of it.
- Set it in `store_grant` (`manager/linking.rs`) from `grant.tokens.access_token`, and in `keep_grant` (`manager/credentials.rs`) when a refresh rotates the token. Nothing new is logged.
- Add `links: Vec<LinkedAccount>` to `AuthSummary`: every link of the active identity, usable or not, in link order. The struct already derives `Default`, so test literals with `..Default` keep compiling.
- Update the struct literals of `LinkedAccount` in tests (`vault/tests.rs`, the claude/chatgpt/openrouter provider tests, `aura-app` `held_members.rs`) with `token_tail: None`.

## Carrying them to the UI

- In `crates/ui/aura-ui/src/events/views/account.rs` add `LinkedPlanView` (id, `provider_id`, `provider` name, `email`, `tier: Option<String>`, `token_tail: Option<String>`, `linked_at_ms`, `status: LinkedPlanStatus`) and `LinkedPlanStatus { Active, PlanDisabled, NeedsSignIn { reason } }`, re-exported from `events`. Add `masked_token(tail) -> String` giving `••••abcd` (at most the last 4 characters of what it is given). The view never holds a full token.
- Add `linked: Vec<LinkedPlanView>` to `UiCommand::SetModels` (two lines; `command.rs` stays under 500). In `select.rs`, map `self.auth.links` field by field next to `account_view`, as that function does for the zOS account.
- Every `SetModels { .. }` literal gets `linked: Vec::new()` (about 25 sites in aura-ui-terminal tests, aura-desktop tests, `snapshot/fixtures.rs`, `demo/mod.rs`). The desktop fixture and demo get one linked Claude plan so screenshots show the page.
- In the terminal, `Account` gains `linked: Vec<LinkedPlanView>`, set in the `SetModels` arm of `commands/mod.rs` next to `zos` (not as another argument of `cmd_set_models`, which would hit `too_many_arguments`).

## Profile › Plans

Split `app/profile.rs` into `app/profile/mod.rs`, `app/profile/plans.rs` and `app/profile/tests.rs`. Plans shows:

```text
CLAUDE MAX 20X                      (one heading per linked plan)
  Provider   Claude
  Plan       Max 20x | unknown
  Email      ada@x.com | unknown
  Token      ••••abcd | unknown
  Linked     2025-06-15 15:06 UTC
  Status     active (accent dot) | plan usage not enabled | sign in again: <reason> (error dot)
LINK A PLAN
  Claude      add another account | sign in
  ChatGPT     add another account | sign in
  OpenRouter  replace the key | add a key
  Model defaults   Settings › Models
```

- A heading names each plan as `LinkedAccount::plan_name` does (provider plus tier). Two plans with the same heading get `· email` after it.
- Missing values read `unknown` in the quiet tone; nothing is made up.
- With no plans, one quiet row says `none linked yet` above the Link rows.
- A new `RowAction::LinkPlan(&'static str)` brings Home to the front and calls the existing `start_link(provider, false)` from `slash/account.rs` (made `pub(in crate::app)`), the same flow as `/login claude`. After the link, `publish_auth` already re-sends `SetModels`, so the new plan shows at once.
- A new `RowAction::OpenModelSettings` row runs `open_settings("models")`, pointing to where the model block went.
- Settings › Account replaces its bare "Linked plans" list with the same shared rows (`linked_plan_rows`, `link_plan_rows`), so the two pages agree.

## Settings › Models

Remove the Model, Route and Thinking rows from Profile › Plans. Settings › Models keeps Model, Thinking and Plan fallback through the same `RowAction`s and events, and gains Gate's Route as a quiet info row (the only thing Profile showed that Models didn't). Nothing about saving changes: `ModelSelection::persist` and the saved prefs are untouched, so existing users keep their defaults. Update the doc tables in `settings/mod.rs` and the profile module doc.

## Tests

- `aura-core-auth`: `token_tail` keeps only the last 4 characters and gives `None` for a short token; a `LinkedAccount` JSON without the field loads with `None`.
- `aura-auth` (`manager/tests/accounts.rs`): linking stores the tail, not the token (the summary's links and their `Debug` don't contain the access token); linking a second Claude account puts both in `summary().links` in order, each with its own email, tail and date; a refresh updates the tail (`refresh.rs`).
- `aura-ui`: `masked_token` shows `••••` and the last 4 characters only.
- `aura-app` (`model_selection/tests/options.rs`): `ui_command` carries the linked plans with tier, email, tail, date and status, and `unknown`-able fields stay `None`.
- Terminal (`app/profile/tests.rs`): Profile shows each plan's details with the token masked and the full token absent; an old link shows `unknown`; a second plan in a new `SetModels` appears straight away; the Link row for Claude sends `UiEvent::LinkSubscription { provider: "claude", paste: false }` and brings Home to the front; Profile › Plans no longer shows the model rows, and Settings › Models shows the same model, thinking and route values the session sent and stepping Thinking sends the same `SetThinking` event as before.
- Desktop (`shell/tests/dock.rs`): the window's Profile shows a linked plan's email and masked token.

## Docs and changelog

- `docs/design-system.md`, section "Settings, Home and Profile": describe the Plans page (per-plan heading, detail rows, masked token, Link rows) and that model defaults live in Settings › Models.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: add a "Profile and Settings pages" section after The Dock with the layout above, the tones, the masking rule and the **Decisions** below.
- `repos/aura-harness/changelog.d/profile-plan-details-models-section-rus419.md`.

## Decisions

- The token shown is the access token's last 4 characters, kept as a non-secret tail in the link index and updated on refresh. The UI never receives the full token, so there is no reveal button; masked is the only state.
- Linking another plan reuses `/login <provider>`'s browser flow from Profile; a provider that allows one link (OpenRouter) says "replace the key".
- Settings › Models already existed, so the move is: the copy in Profile goes, Models gains Route, and Profile links to Models.
- `created_at` is the date shown; a re-sign-in to the same account resets it, as today.

## Coordination

RUS406 works on the status line under the chat input (renderer input files); this change touches `SetModels` and the settings/profile modules, so a conflict, if any, is in test literals of `SetModels` and is resolved by adding `linked: Vec::new()`.

## Finishing

Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, the tests of `aura-core-auth`, `aura-auth`, `aura-ui`, `aura-app`, `aura-ui-terminal` and `aura-desktop`, and `bash scripts/check_file_size.sh`, then `git_ship`.
