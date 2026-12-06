---
name: 'channel_queue_clear flake: already fixed on main, ship nothing'
overview: The "Merges into" failures RUS463 and RUS462 saw came from branches based on main before RUS457's fix (e10404f3). On current main the test no longer fails, including under RUS462's load, so no code change ships.
created_at: 2026-12-05T08:23:08Z
author: 0f54ac1541febbaf07103a5e483b05fe0c72426a7a8e9f6e106cc84b24f2c539
model: claude/claude-opus-5-5
machine: aura-rus466-0f54
todos:
- id: report
  content: Report the cause and numbers to COO2; ship nothing
  status: pending
---

# channel_queue_clear flake: already fixed on main, ship nothing

The "Merges into" failures RUS463 and RUS462 saw came from branches based on main before RUS457's fix (e10404f3). On current main the test no longer fails, including under RUS462's load, so no code change ships.

## Todos

- [ ] Report the cause and numbers to COO2; ship nothing

<!-- end of generated header: edit below -->

## What caused the failure

Clicking the clear button posts the "Press y to confirm" notice, and pressing `n` posts "Cancelled". A notice raises the side panel's bottom border on the real clock, easing out over 200 ms (`app/notifications.rs`), and the border is drawn over QUEUE's docked `Merges into main` row. Before e10404f3, the test drew its second frame while "Cancelled" was still raising the border. If the thread got descheduled for about 12 ms or more between pressing `n` and that frame, the lift rounded up to a whole row. That row covered the target row, and `on_target` panicked in `support.rs:297` with `"Merges into" not in`.

RUS457's fix (`rewind` 50 ms, then `clear_notification()` before the second click) removes the dependence on timing. Dismissing a notice while the border is moving starts a move from the last frame's lift, which is 0 because the first frame had no notice, to 0. `band()` ends that move at once, so the second frame always has the border down, however late it is drawn. This is not an app bug: a user who clicks again while a notice is up sees the border over the row on purpose.

## Whose base had the fix

- RUS463's branch (ddfcc8472e) was based on 8797165b76 (05:46), which does not contain e10404f3 (06:26).
- RUS462's branch (18a59d3de5) has the same base, 8797165b76, so both its "before" and "after" runs were on code before the fix.

## Measurements

| Build | Load | Runs | Failures of this test |
|---|---|---|---|
| Before the fix (HEAD with the test file from before e10404f3) | 6 full-crate runs at once on 4 cores, 50 rounds | 300 | 14 (all `support.rs:297`, "Merges into") |
| Main 429b9fdaf8 | 6 runs at once on 4 cores, 50 rounds | 300 | 0 |
| Main | 3 runs at once, 60 rounds | 180 | 0 |
| Main | serial full-crate runs | 200 | 0 |
| Main | single test while 4 full-crate loops ran | 1500 | 0 |

Two throwaway experiments in a copy under `/tmp`, not shipped, confirm the cause:

- The old test with a 50 ms sleep before the second click failed 10 of 10 times with the same panic.
- The fixed test with sleeps of 0 to 500 ms between every step passed 10 of 10 times.

The FILES and chat loading waits (`hold_loading_waits`) do not affect QUEUE's target row, so they play no part here.

## Decision

Ship nothing: the test is already deterministic on main. No branch, changelog fragment or merge-queue entry is needed.
