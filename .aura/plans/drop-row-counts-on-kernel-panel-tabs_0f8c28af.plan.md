---
name: Drop row counts on kernel panel tabs
overview: Stop the Kernel panel (KERNEL, MEMBERS, POLICIES, INBOX, MEMORY) from showing a count in its header bar, remove the code that existed only to produce those counts, and update the tests and docs that asserted them.
created_at: 2026-12-04T06:35:30Z
author: b4e6ffc538b4bdf38afec801fdd32eb4fd7268df439aff6ce6c73e95e991f00e
model: claude/claude-opus-5-5
machine: aura-rus329-b4e6
todos:
- id: header-info
  content: Make record_panel.rs header_info return only POLICIES' info; fix doc comments
  status: pending
- id: drop-inbox-counts
  content: Delete App::inbox_header_counts and update RecordsTab::layout doc
  status: pending
- id: terminal-tests
  content: Update members, inbox and memory tests; add no_kernel_panel_tab_shows_a_count
  status: pending
- id: desktop-test
  content: Rework aura-desktop chrome test to use POLICIES' AGENT/ASK info
  status: pending
- id: docs
  content: Update STYLEGUIDE.md, tab_bar.rs doc example and add changelog.d entry
  status: pending
- id: verify
  content: Run fmt, clippy, tests for aura-ui-terminal and aura-desktop, file size check
  status: pending
- id: ship
  content: git_ship and report changes plus merge queue observations to COO2
  status: pending
---

# Drop row counts on kernel panel tabs

Stop the Kernel panel (KERNEL, MEMBERS, POLICIES, INBOX, MEMORY) from showing a count in its header bar, remove the code that existed only to produce those counts, and update the tests and docs that asserted them.

## Todos

- [ ] Make record_panel.rs header_info return only POLICIES' info; fix doc comments
- [ ] Delete App::inbox_header_counts and update RecordsTab::layout doc
- [ ] Update members, inbox and memory tests; add no_kernel_panel_tab_shows_a_count
- [ ] Rework aura-desktop chrome test to use POLICIES' AGENT/ASK info
- [ ] Update STYLEGUIDE.md, tab_bar.rs doc example and add changelog.d entry
- [ ] Run fmt, clippy, tests for aura-ui-terminal and aura-desktop, file size check
- [ ] git_ship and report changes plus merge queue observations to COO2

<!-- end of generated header: edit below -->

## How the count gets on screen today

The desktop app's kernel panel at the top right is drawn by `aura-ui-terminal` and handed to the desktop as hosted chrome. `render_record_panel` in `crates/ui/aura-ui-terminal/src/renderer/record_panel.rs` builds the bar's info cell with `header_info`. That function returns a count for four of the five tabs: `N RECORDS` on KERNEL, `N AGENT(S)` on MEMBERS, `N NEW` or `N THREAD(S)` on INBOX (from `App::inbox_header_counts`) and `N MEMORY/MEMORIES` on MEMORY. POLICIES shows the agent's `MODE/APPROVAL` (for example `AGENT/ASK`). That is a setting, not a count, so it stays. The desktop draws whatever lands in `PaneChrome::info`, so it has no count logic of its own.

All paths below are under `repos/aura-harness/`. The work happens on the branch already made for this task, `aura/drop-row-counts-on-kernel-panel-tabs-rus329`.

## The code change

- In `record_panel.rs`, `header_info` becomes the POLICIES info only. It returns `super::policies::header_info(app, theme)` on POLICIES and `None` on every other tab. Its doc comment, and the one on `render_record_panel`, stop mentioning counts.
- Delete `App::inbox_header_counts` from `crates/ui/aura-ui-terminal/src/app/inbox/mod.rs`. The header was its only caller.
- `RecordsTab::layout` in `app/members/mod.rs` keeps `with_info_kept`, because POLICIES still uses the info cell. Only its doc comment changes, from "the open tab's count" to "POLICIES' mode". The layout stays the same so tab widths don't move while others work on the UI.
- The generic header component (`HeaderInfo::count`, `renderer/header`) stays as it is. Detail views such as record lines, messages and todos still use it, and its tests use made-up data.

## Tests

Tests that only checked the count are removed or turned into one regression test. Tests that also cover something else lose only the count assertion.

- `renderer/members.rs`: `the_kernel_tab_keeps_its_record_count_beside_the_tabs` is replaced by `no_kernel_panel_tab_shows_a_count`. With host chrome on, it opens KERNEL, MEMBERS, INBOX and MEMORY in turn and asserts that the Records `pane_chrome()` entry has `info == None`, since that is exactly what the desktop draws. It also renders without host chrome and asserts that `0 RECORDS` is not on screen. In the same file, drop the `3 AGENTS │` and `1 AGENT │` assertions, and change `hosted_kernel_bars_hand_the_front_end_every_tab` to expect `chrome.info` to be `None`.
- `renderer/inbox/tests.rs`: rename `the_inbox_bar_counts_unread_threads` to `the_inbox_bar_shows_its_tab_and_no_keys` and drop its `2 NEW │` line. Drop the `0 THREADS │` line from `an_empty_inbox_says_so`.
- `app/inbox/tests.rs`: the `inbox_header_counts()` assertions really check read/unread tracking, so they stay as checks through a small local helper. `unread_threads(&app)` counts `InboxRow::Thread { unread: true, .. }` in `app.inbox_rows()`. Each assertion compares against the old tuple's first value.
- `app/memory/tests.rs`: drop the `"2 MEMORIES"` needle.
- `crates/surface/aura-desktop/src/chrome/tests/mod.rs`: `the_kernel_bar_has_its_tabs_and_keeps_its_count` becomes `the_kernel_bar_has_its_tabs_and_the_policy_info`. POLICIES is the active tab and `AGENT/ASK` is the info, which is the one real case left of info beside tabs. The rest of the layout checks stay the same.

## Docs and changelog

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around lines 330 to 355 and 368): the Kernel bar's info cell shows POLICIES' `MODE/APPROVAL` and nothing on the other tabs. The example bar loses `3 AGENTS`, and the "like every other count" wording goes.
- `app/tab_bar.rs` module doc example: replace `128 RECORDS` with a non-count info such as `AGENT/ASK`.
- Add `changelog.d/drop-row-counts-on-kernel-panel-tabs-rus329.md` under `### The Kernel panel's tabs no longer show a count` with a `##### Changed` bullet. It goes in `repos/aura-harness/changelog.d/`.

## Checks and shipping

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

A final `search_code` for `inbox_header_counts`, ` RECORDS │` and `AGENTS │` should find nothing left. Then call `git_ship`. The report back to COO2 lists the changed files and anything unusual seen in the merge queue result.
