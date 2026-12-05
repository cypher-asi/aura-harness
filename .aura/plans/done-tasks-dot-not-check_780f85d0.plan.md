---
name: 'Done tasks: dot, not check'
overview: Make every finished task or to-do in the TASKS panel show the filled success dot, dropping the green check that unproved finished items get today, with a table test over every path to done.
created_at: 2026-12-05T00:50:19Z
author: 9381af804dff1b1f7e9505a48fb656dea4ca6269e05e0bd5664904b30175b3ad
model: claude/claude-opus-5-5
machine: aura-rus414-9381
todos:
- id: mark
  content: Remove TaskMark::Closed and DONE_MARK; map unproved Completed/Closed todos and Closed tasks to the success dot; update docs and diagrams
  status: pending
- id: tests
  content: Move marker tests to renderer/tasks/mark_tests.rs and add table tests over every path to done plus cancelled
  status: pending
- id: changelog
  content: Add changelog.d/done-tasks-dot-not-check-rus414.md
  status: pending
- id: verify
  content: Run fmt, crate tests, clippy and the file-size check
  status: pending
- id: ship
  content: git_ship and report the one-line cause to COO2
  status: pending
---

# Done tasks: dot, not check

Make every finished task or to-do in the TASKS panel show the filled success dot, dropping the green check that unproved finished items get today, with a table test over every path to done.

## Todos

- [ ] Remove TaskMark::Closed and DONE_MARK; map unproved Completed/Closed todos and Closed tasks to the success dot; update docs and diagrams
- [ ] Move marker tests to renderer/tasks/mark_tests.rs and add table tests over every path to done plus cancelled
- [ ] Add changelog.d/done-tasks-dot-not-check-rus414.md
- [ ] Run fmt, crate tests, clippy and the file-size check
- [ ] git_ship and report the one-line cause to COO2

<!-- end of generated header: edit below -->

## Why some items had checks

The panel in the screenshot is the channel panel's TASKS tab (`crates/ui/aura-ui-terminal/src/renderer/tasks/`), which the desktop app paints. Each row's marker comes from `TaskMark` in `renderer/tasks/mark.rs`. `TaskMark::of_todo` returns the success dot only when `TodoView::is_done()` holds, that is when the state is `Completed` and the proof is verified (`TodoProof::is_verified`: a report whose pushes are known, `Shipped`, `Landed` or `Marked`). Every other finished item (completed with no proof, completed with a report whose pushes could not be read, or in the `Closed` state) becomes `TaskMark::Closed`, which draws a green `✓` and still reads "done". A task in `TaskState::Closed` takes the same check. Items waiting on the user ("needs you") are closed by the coordinator or the user marking them completed, with no proof, so they get the check. RUS313's item most likely had a report whose pushes were lost, so the check too.

**One line for the report:** items finished without verified proof (closed by the coordinator or user, a needs-you item, or a report whose pushes could not be read) were drawn as `TaskMark::Closed`, a green check, while proved ones got the success dot.

## The change

In `renderer/tasks/mark.rs`, remove the `TaskMark::Closed` variant and the `DONE_MARK` constant. `of_todo` returns `Dot(StatusDot::Ok)` for `Completed` and `Closed` whether proved or not, and `of_task` returns it for `TaskState::Closed` as for `Completed`. `word()` keeps saying "done" for them. Update the module docs to say all finished work gets the filled dot.

Other markers stay as they are: not started is the empty box, in progress the busy dot (or the aura for a running task), failed the red dot, a stale failure the off dot. Cancelled keeps its muted barred circle `⊘` and reads "cancelled": done and cancelled are meant to look different, and that is kept.

The doc diagrams in `renderer/tasks/mod.rs` and `app/tasks/mod.rs` show done rows as `✓`; change those row markers to `●` (leaving the plan header's `✓ 5/5` progress and the failed `✗`).

The TO-DO drawer under the chat (`renderer/todo_drawer/rows/item.rs`) is out of scope: it already uses the filled dot for proved items and a hollow dot with "closed" for unproved ones, so its marker and word agree; RUS408 and RUS409 are also working there.

## Tests

`renderer/tasks/tests.rs` is at the 500-line limit, so move the marker tests (helpers `task_line`, `todo_line`, `first_mark` and the tests from line 362 on) into a new `renderer/tasks/mark_tests.rs`, declared in `renderer/tasks/mod.rs` as `#[cfg(test)] mod mark_tests;`, and drop the imports that become unused in `tests.rs`.

Replace the two check tests with one deterministic table test, `every_finished_todo_shows_the_success_dot`, over each path to done, asserting the drawn first mark is the `StatusDot::Ok` glyph in its color and the word is "done":

- `Completed` with `TodoProof::Marked` (the list owner's turn did it).
- `Completed` with `TodoProof::Reported { pushed: Some(vec![]) }` (an agent's report, nothing pushed).
- `Completed` with `TodoProof::Shipped` and with `TodoProof::Landed`.
- `Completed` with `TodoProof::Reported { pushed: None }` (report whose pushes were lost).
- `Completed` with no proof, content made with `TodoView::needs_you_content` (a needs-you item closed by the coordinator or user).
- `Closed` with no proof (superseded or closed).

A second test, `every_finished_task_shows_the_success_dot`, covers `TaskState::Completed` and `TaskState::Closed`, and checks `TaskState::Cancelled` and `TodoState::Cancelled` keep `CANCELLED_MARK` in muted reading "cancelled". Keep the existing not-started test in the moved file.

## Shipping

Add `repos/aura-harness/changelog.d/done-tasks-dot-not-check-rus414.md` (a `###` title and a `##### Fixed` bullet saying every finished item on TASKS now shows the filled dot). Run `cargo fmt`, `cargo test -p aura-ui-terminal tasks::` and `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings` and `bash scripts/check_file_size.sh` from `repos/aura-harness`, then `git_ship`.
