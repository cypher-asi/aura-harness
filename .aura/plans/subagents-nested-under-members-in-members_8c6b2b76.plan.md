---
name: Subagents nested under members in MEMBERS
overview: Show each channel member's subagents nested under it in MEMBERS by default, as PROJECTS shows an agent's spawns, so their rows appear while they work and leave when the hub archives them on finishing; terminal and desktop share it.
created_at: 2026-12-09T07:29:52Z
author: 38541e86d32bf0fed3bf06ed9b197a236f350eb1603ef8b2b76b7e379a9a9111
model: claude/claude-opus-5-5
machine: aura-rus775-3854
todos:
- id: fold-default
  content: 'Flip MEMBERS fold default: folded_members set in ChannelState, fold.rs and side.rs'
  status: pending
- id: keep-selection
  content: Keep the MEMBERS highlight by member id across set_channels
  status: pending
- id: tests
  content: 'Terminal tests: appear, nest, clear, fold; app selection test; remove unfold helper; update snapshots'
  status: pending
- id: desktop-test
  content: 'Desktop pointer test: nested subagent row shows and clears'
  status: pending
- id: docs
  content: Module docs, STYLEGUIDE, changelog entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, file-size check, tests; rebase on main; git_ship
  status: pending
---

# Subagents nested under members in MEMBERS

Show each channel member's subagents nested under it in MEMBERS by default, as PROJECTS shows an agent's spawns, so their rows appear while they work and leave when the hub archives them on finishing; terminal and desktop share it.

## Todos

- [ ] Flip MEMBERS fold default: folded_members set in ChannelState, fold.rs and side.rs
- [ ] Keep the MEMBERS highlight by member id across set_channels
- [ ] Terminal tests: appear, nest, clear, fold; app selection test; remove unfold helper; update snapshots
- [ ] Desktop pointer test: nested subagent row shows and clears
- [ ] Module docs, STYLEGUIDE, changelog entry
- [ ] fmt, clippy -D warnings, file-size check, tests; rebase on main; git_ship

<!-- end of generated header: edit below -->

## What is there today

The hub already lists a member's subagents as channel members (`MemberRole::Subagent`, joined in `channels/join.rs`), nested depth-first under the member (`nest_members`), and drops them from the list once they finish and are archived after their report reached the parent (`agents/finished.rs`, `split_archived`). The terminal renderer already draws them with PROJECTS' tree guides, fold chevron and spinner (`channel_side.rs`, `spawn_guides`, `status_guides`).

The gap is the fold default: `ChannelState::unfolded_members` makes every member with subagents start **folded**, and while the member works its spinner stands in for the `▸`, so the user never sees the subagents. PROJECTS does the opposite: agents start open, and only ids in `collapsed_agents` are folded.

## Change

- Flip the default to PROJECTS' behaviour: replace `unfolded_members` with `folded_members` (members the user folded, by id). `fold.rs` takes the folded set; `is_folded` is "has subagents and its id is in the set". Revealing a member removes the ids above it from the set. A click on the chevron, Space or Right still fold and open it.
- Keep the MEMBERS highlight on the same member by id when a new channel list arrives (`set_channels`), since subagent rows now come and go above it; it used to be a bare index and jumped.
- Naming stays `channel_member_row_name`'s (RUS771): a subagent's row is its subtask, `subagent` before it has one, code at the right.
- Docs: `fold.rs`, `side.rs`, `channel_side.rs` module docs and STYLEGUIDE's MEMBERS paragraph say subagents show nested while they work and leave once they finish.

## Tests

- Terminal renderer: a subagent appears nested under its member (`└──` guide, second row with its step), a second one gets `├──`, it clears when the next channel list no longer has it (member back to its dot), the member folds over it on a click and spins while a folded subagent works.
- App: the highlight stays on its member as subagents appear and leave.
- Desktop: a pointer-level test that the nested row shows and clears in the desktop shell.
- Drop the `unfold_channel_members` test helper and update snapshots that now show subagent rows.

## Decisions

- Data-driven, not a client filter: rows go away when the hub archives the subagent (report delivered), the same rule PROJECTS follows. A failed subagent stays, red, as in PROJECTS, so a failure isn't hidden.
- A member the user folds stays folded (by id) until unfolded, also as PROJECTS does.
