### Profile shows each linked plan's details; model defaults in Settings › Models

##### Added

- Profile › Plans (and Settings › Account) list every linked plan with
  its provider, tier, account email, the token masked to `••••` and its
  last four characters, the date it was linked and its status. A plan
  that needs a new sign-in says why, and its status row starts the
  sign-in. A detail a plan doesn't carry reads `unknown`.
- A LINK A PLAN group with a row per provider (Claude, ChatGPT,
  OpenRouter) runs the same flow as `/login <provider>`, so another
  account of the same or a different provider can be linked from
  Profile; the new plan shows as soon as the session re-sends the plans.
- `LinkedAccount::token_tail` (aura-core-auth) keeps the access token's
  last four characters, set when a plan is linked and when its token
  refreshes; tokens under twelve characters keep none. Links stored
  before it load with none.
- `AuthSummary::links`, `aura_ui::events::LinkedPlanView`,
  `LinkedPlanStatus`, `masked_token` and `UiCommand::SetModels::linked`
  carry the plans to the UI without any token.

##### Changed

- The model, Gate's route and the thinking level left Profile › Plans:
  the model defaults live in Settings › Models, which gains the Route
  row. Profile keeps a "Model defaults" row that opens it. Saved values
  and behaviour are unchanged.

##### Notes

- Unexplained: with the desktop snapshot fixture's sample plan set to
  `LinkedPlanStatus::NeedsSignIn`, the desktop test
  `shell::pointer::tests::strip_slide::an_agents_strip_slides_up_and_back_down`
  failed every time at "the plain frame" (a repaint after the strip
  settled differed from the frame before it), though nothing on Home
  reads the linked plans. The fixture's plan is `Active` now and the
  test passes. If it fails again after a change to `SetModels::linked`
  or the account state, start from what repaints when a plan needs a
  sign-in.
