---
name: 'Land PR 598: click agent name to open chat'
overview: 'Get RUS429''s finished sender-link feature (PR #598, branch aura/click-agent-name-to-open-its-chat-rus429) onto main without rebuilding it, resolving conflicts with main only if the queue rejects it again.'
created_at: 2026-12-05T02:15:05Z
author: b4e78319859b424b62bb0998dca6265501d47355b0aa7a91f99c282413f535cd
model: claude/claude-opus-5-5
machine: aura-rus438-b4e7
todos:
- id: checkout
  content: Check out RUS429's branch and merge origin/main, resolving renderer conflicts by keeping main's layout and re-applying the sender links
  status: pending
- id: checks
  content: Run fmt check, clippy -D warnings, the file-size check and the aura-ui-terminal and aura-desktop tests
  status: pending
- id: ship
  content: Ship from the branch with git_ship
  status: pending
- id: confirm
  content: 'Confirm PR #598 landed on main, or fix the queue failure on the same branch and ship again'
  status: pending
---

# Land PR 598: click agent name to open chat

Get RUS429's finished sender-link feature (PR #598, branch aura/click-agent-name-to-open-its-chat-rus429) onto main without rebuilding it, resolving conflicts with main only if the queue rejects it again.

## Todos

- [ ] Check out RUS429's branch and merge origin/main, resolving renderer conflicts by keeping main's layout and re-applying the sender links
- [ ] Run fmt check, clippy -D warnings, the file-size check and the aura-ui-terminal and aura-desktop tests
- [ ] Ship from the branch with git_ship
- [ ] Confirm PR #598 landed on main, or fix the queue failure on the same branch and ship again

<!-- end of generated header: edit below -->

## Where the PR stands

PR #598 is open with head `57926e8a`. Its only queue comment (02:03) reported conflicts with main at `6424997f` in `renderer/chat_lines/doc/mod.rs` and `renderer/chat_panel/rows.rs`. That comment came before the current head. RUS429 then merged main in at 02:08 (`20ce076f`, "sender links with the gap-above-each-block layout and lone inbox text"), so the conflict is already resolved on the branch.

Main has moved by one entry since then (`c0ed811f`, a rustfmt fix that reorders aura-ui-terminal's app module declarations). `git merge-tree` of current main with the branch is clean. The diff is 25 files, about 880 lines, all in aura-desktop, aura-ui-terminal and `docs/design-system.md`.

## How I will land it

I will work on RUS429's branch, as COO2 asked, not on my own fresh branch.

- Check out `aura/click-agent-name-to-open-its-chat-rus429` and merge `origin/main` into it. Today this is a clean merge. If main has moved again and conflicts show up in the chat renderer files (`rows.rs`, `chat_lines/doc/mod.rs`, desktop `chat/block.rs`), I keep main's layout and re-apply the sender-link pieces on top of it: the header name and avatar hit spans and the avatar link rows.
- From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, and `cargo test -p aura-ui-terminal -p aura-desktop`. If a function is over 50 lines, I split it into named steps and do not allow the lint.
- Ship with `git_ship` from that branch. The queue merges main in, runs the pre-ship check and re-enters the entry.
- Watch the PR. If it lands, confirm `57926e8a` (or the new head) is an ancestor of `origin/main`. If the queue reports a conflict or a failing check, pull main, fix it on the same branch and ship again.

## Changelog

The repo uses `changelog.d/` folders. I will add an entry under `repos/aura-harness/changelog.d/`, named after the branch's last part, only if the branch doesn't already have one. The feature is RUS429's, so I won't write it again.

## Risks

The entries ahead of it in the queue touch the same renderer files. A merge that is clean as text can still break the build or the sender-link tests (`renderer/tests/sender_links.rs`, `shell/pointer/tests/sender_links.rs`). The crate-level tests above are there to catch that before the queue does.
