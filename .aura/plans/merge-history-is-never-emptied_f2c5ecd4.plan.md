---
name: Merge history is never emptied
overview: 'Stop a reset or fresh queue file from emptying merge-history.jsonl: the history file only grows, disagreements are warned about and the history kept, and a fresh queue reads its mark from the history.'
created_at: 2026-11-30T03:51:17Z
author: e5d40dfeea33e3aa5a8726926baa3517f464426665244253cdcc37d0499cb385
model: claude/claude-opus-5-5
machine: aura-rus207-e5d4
todos:
- id: branch
  content: Start a fresh task branch
  status: pending
- id: append
  content: Make History::append append-only with recount, torn-line close and tail dedupe
  status: pending
- id: load
  content: Read the mark from the history on a fresh or reset queue file
  status: pending
- id: tests
  content: Add the three tests and update the torn-line test
  status: pending
- id: ship
  content: Changelog, fmt, clippy, test, git_ship
  status: pending
---

# Merge history is never emptied

Stop a reset or fresh queue file from emptying merge-history.jsonl: the history file only grows, disagreements are warned about and the history kept, and a fresh queue reads its mark from the history.

## Todos

- [ ] Start a fresh task branch
- [ ] Make History::append append-only with recount, torn-line close and tail dedupe
- [ ] Read the mark from the history on a fresh or reset queue file
- [ ] Add the three tests and update the torn-line test
- [ ] Changelog, fmt, clippy, test, git_ship

<!-- end of generated header: edit below -->

## Cause

`History::append` cuts the file back to the queue file's `HistoryMark` before appending. A corrupt `merge-queue.json` is moved aside and the queue restarts with `HistoryMark::default()` (0 bytes), so the next archive calls `set_len(0)` and every landed merge is gone.

## Fix

- `History::append` never calls `set_len`. When the file length equals the mark it appends as before. When it differs (longer: an archive whose queue file was never saved, or a reset queue; shorter: a cut file) it logs a warning, keeps the file, counts its whole lines again, and appends after them. A torn last line is closed with a newline rather than cut, so readers skip it as an unreadable line.
- To keep the crash case free of duplicates without cutting, lines past the old mark that are byte-identical to an entry being appended are not written again.
- `QueueStore::load` reads the mark from the history file (`History::committed`, a count of whole lines) whenever the queue file is missing or moved aside, so readers see the history at once. A history that can't be read is warned about and counted as zero, which is now safe because append never shortens.

## Tests

- In `store.rs`: a corrupt queue file moved aside keeps the full history after the next archive, and the reset queue's mark counts it.
- In `history/tests.rs`: archiving never shortens the file (byte prefix kept across appends with stale, zero and too-large marks); a mismatch is warned about (tracing capture if available in dev-deps, else assert the kept history) and the history kept; the crash case still writes each entry once.
- Update `a_file_shorter_than_its_mark_is_counted_again` to the torn line being kept as a skipped line.

Changelog entry in `repos/aura-harness/changelog.d/`.
