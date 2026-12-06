---
name: Name the account on sign-in and plan-limit holds
overview: Make the model layer name the linked plan account(s) that refused a call, and carry that through every place a held member shows up (row, chat, peers' view, the coordinator's members_now, and the "Members held" post and notice), with members grouped by account and a plain "account unknown" when the error names none.
created_at: 2026-12-05T01:18:31Z
author: 805bb5677124a1411a87c3a11e7026073c4811d6ad9ce008e86de34a94672792
model: claude/claude-opus-5-5
machine: aura-rus425-805b
todos:
- id: auth-naming
  content: Add PlanAccount::describe, name_accounts and accounts_named to aura-core-auth, with tests
  status: pending
- id: pool-names
  content: PlanPool collects refused or limited accounts and names them in the error; LimitReached gets an account field
  status: pending
- id: app-account
  content: Add recover/account.rs and name the account in sign_in_note, plan_note, state_of and members_now
  status: pending
- id: troubles-group
  content: Give Line its accounts, strip the marker in quoted, and group the post and notice by account with an unknown heading
  status: pending
- id: row-fields
  content: Add held_account and held_on_plan_limit to AgentSummary, set them in mark_status, and render them in terminal held_status.rs
  status: pending
- id: tests
  content: 'Add tests: account carried, two accounts grouped, unknown account, pool naming, row text'
  status: pending
- id: gates-ship
  content: Run fmt, clippy -D warnings, crate tests and the file-size check, add the changelog fragment, git_ship
  status: pending
---

# Name the account on sign-in and plan-limit holds

Make the model layer name the linked plan account(s) that refused a call, and carry that through every place a held member shows up (row, chat, peers' view, the coordinator's members_now, and the "Members held" post and notice), with members grouped by account and a plain "account unknown" when the error names none.

## Todos

- [ ] Add PlanAccount::describe, name_accounts and accounts_named to aura-core-auth, with tests
- [ ] PlanPool collects refused or limited accounts and names them in the error; LimitReached gets an account field
- [ ] Add recover/account.rs and name the account in sign_in_note, plan_note, state_of and members_now
- [ ] Give Line its accounts, strip the marker in quoted, and group the post and notice by account with an unknown heading
- [ ] Add held_account and held_on_plan_limit to AgentSummary, set them in mark_status, and render them in terminal held_status.rs
- [ ] Add tests: account carried, two accounts grouped, unknown account, pool naming, row text
- [ ] Run fmt, clippy -D warnings, crate tests and the file-size check, add the changelog fragment, git_ship

<!-- end of generated header: edit below -->

## How it works today

A member is held when its turn ends on `Trouble::SignIn(why)` or `Trouble::PlanLimit(why)` (`crates/surface/aura-app/src/event_loop/recover/trouble.rs`). `why` is only the model error text, for example `API error (status 401): OAuth access token has been revoked.` Nothing in that text says which account refused. The only place that knows is `PlanPool` (`crates/model/aura-model/src/plan_pool/mod.rs`): it tries each linked account (`PlanAccount`, built from the same `LinkedAccount` the auth manager stores and the Settings Profile shows) and, when all refuse, returns the first sign-in error or the soonest `LimitReached`, losing the accounts.

The hold then shows up in five places, none of which names an account:

- the member row: `AgentSummary::waiting_for_sign_in` becomes "Waiting for sign-in" in `aura-ui-terminal/src/renderer/channel_side.rs`, which the desktop app draws too, since it renders the terminal `App` on a grid;
- the member's chat: `sign_in_note` and `plan_note` in `recover/mod.rs`;
- the peers' view: `state_of` in `event_loop/standing.rs`;
- the coordinator's `members_now`: `state_word` in `channels/prompt.rs` ("held: sign-in");
- the "Members held until you act" channel post and the coordinator notice in `coordinator_view/troubles.rs`, grouped only by identical text.

Cloud members send only the failure text (`Trouble::of_message`), so whatever names the account has to survive as text.

## Design: the model layer names the account, the app reads it back

The account is named once, where it is known, and written into the error text with a fixed, readable marker. Everything downstream parses that marker instead of guessing. This works the same for local turns and cloud turns, and it reuses `PlanAccount` (the auth manager's link data) rather than a second source.

**aura-core-auth** gets a small module, `src/oauth/named.rs` or `src/named.rs`, so `oauth.rs` (361 lines) stays small:

- `PlanAccount::describe()` returns `Claude Max, ann@example.com`, or `OpenAI ChatGPT Plus, bob@example.com`; without a known tier it drops the tier, as in `Claude, ann@example.com`. It uses only provider, tier and label, never a token.
- `name_accounts(message, &[&PlanAccount]) -> String` appends ` (account: …)` or ` (accounts: …; …)`.
- `accounts_named(text) -> (String, Vec<String>)` splits that marker off the end of the text and returns the text without it plus the named accounts. When there is no marker it returns an empty list.

**aura-model `PlanPool`**: `Refusals` collects every account that refused the sign-in (`cool`) and every account at its limit. `into_error` names them:

- On a sign-in failure, the `ReasonerError::Api` message gets the accounts that refused.
- On a limit, a new `account: Option<String>` field on `LimitReached` holds the marker text. `Display` appends it after the existing sentence, so `reset_in` and "it resets in" parsing keep working. The four production constructors (`limit.rs`, the `anthropic` and `openai_responses` errors) and the test literals set `account: None`.
- The single-account path, where the resolver lists no accounts, names nothing. Those holds read as "account unknown".

**aura-app** gets a new module, `event_loop/recover/account.rs`, with `held_accounts(why) -> (String, Vec<String>)`, a thin wrapper over `accounts_named`, and phrase helpers. The rest of the app uses them:

- `sign_in_note` and `plan_note` say "Waiting for sign-in on Claude Max, ann@example.com: OAuth access token has been revoked. Sign that account in again (`/login claude`)…". With no account named, they say "Aura can't tell which account refused it: the error doesn't name one." The quoted reason has the marker removed.
- `standing::state_of` puts the account in the peers' `why`.
- `prompt.rs` `member_line` writes `held: sign-in (Claude Max, ann@example.com)` or `held: sign-in (account unknown)`. `state_word` stays `&'static str` for the swarm journal.
- `subagents/status.rs` `mark_status` sets two new row fields for sign-in and plan-limit holds.
- `troubles.rs`: `Line` gets `accounts: Vec<String>`, filled in `note_hold`. `quoted` strips the marker before it truncates, so the 160-character cut can't drop the account. `grouped` puts the lines under one heading per account set ("Claude Max, ann@example.com:"), with "Account unknown (the error didn't name one):" last, and inside a heading still merges members whose text matches. The channel post and the coordinator notice both use it.

**aura-ui `AgentSummary`** gets `held_account: Option<String>` and `held_on_plan_limit: bool`, both `#[serde(default)]` with skip-if-empty. Anything that builds the struct literally, such as `record_loader/lists.rs`, gets the defaults.

**aura-ui-terminal** gets a small new file, `renderer/held_status.rs`, so `channel_side.rs` (467 lines) stays under 500. The sign-in row reads "Waiting for sign-in · Claude Max, ann@example.com" or "Waiting for sign-in · account unknown". A plan-limit hold gets a warning row, "Waiting on a plan limit · …". The desktop picks this up because it draws the terminal UI.

## Decisions

- The account appears as provider, tier when known, and email, separated by commas: `Claude Max, ann@example.com`. The ChatGPT plan is shown as `OpenAI ChatGPT`.
- An unknown account is never inferred, not even from "only one account linked". The text says plainly that the error didn't name one.
- Tokens never enter the text. The marker comes only from `PlanAccount`, which holds no secret. Emails already appear in `PlanPool`'s logs, so they add no new exposure.
- `state_word` and the swarm journal's `state` column stay as they are. The account goes on the coordinator's member line instead.

## Overlap with nearby work

RUS424 is changing revoked-token handling and auto-resume, likely in `recover/mod.rs`, `recover/state.rs` and possibly `plan_pool`. This plan leaves `Recovery` state and the resume logic alone and only changes how notes are worded, to keep conflicts small. If the queue reports a conflict, I resolve it by pulling main. RUS419's Settings Profile reads `LinkedAccount`, and this plan reuses the same type through `PlanAccount`.

## Tests

- **aura-core-auth:** `describe` with and without a tier; `name_accounts` then `accounts_named` round-trips one and two accounts; text with no marker gives an empty list.
- **aura-model `plan_pool/tests.rs`:** two accounts that both answer 401 give an error naming both; a limit on one account names it; the single-account path names none.
- **aura-app `troubles_tests.rs`:** a held line carries its account; two members on different accounts land under two headings in the post and the notice; a hold with no marker lands under "Account unknown"; a long reason still keeps its account.
- **aura-app recover tests:** `sign_in_note` names the account, or says it is unknown.
- **aura-ui-terminal `renderer/tests/member_live_state.rs`:** the row shows the account, or "account unknown".

## Gates and shipping

From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test` for aura-core-auth, aura-model, aura-ui, aura-ui-terminal and aura-app, and `bash scripts/check_file_size.sh`. No dependency changes, so hakari is not needed. The changelog fragment goes in `repos/aura-harness/changelog.d/name-the-account-on-sign-in-holds-rus425.md`, then `git_ship`.
