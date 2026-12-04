---
name: Land q854, then guard the empty GIT_ASKPASS line with a regression test
overview: 'Wait for q854 (RUS301''s branch, PR #438) to reach main and fix it if the queue fails it. Then ship, on a fresh branch from main, a push_auth test that fails if anyone removes the queue git''s empty GIT_ASKPASS line.'
created_at: 2026-12-04T00:14:09Z
author: 115d43bb4b030cc4f2f55b29ca9d0624fd8824ebd897fabea33b91214652375f
model: claude/claude-opus-5-5
machine: aura-rus303-115d
todos:
- id: watch-q854
  content: 'Check PR #438 until q854 is merged on main'
  status: pending
- id: fix-q854
  content: 'If q854 fails: find the cause, get the fix to RUS301 or ship it on my branch carrying RUS301''s head'
  status: pending
- id: start-branch
  content: git_start_task a fresh branch from main once q854 has landed
  status: pending
- id: add-test
  content: Add the core.askPass regression test in push_auth.rs, without GIT_ASKPASS in the test's env
  status: pending
- id: prove-test
  content: Prove the test fails with the GIT_ASKPASS line removed and passes with it
  status: pending
- id: changelog
  content: Add the changelog.d fragment
  status: pending
- id: verify
  content: fmt, clippy, file size and the whole crate's tests with the push rewrite unset
  status: pending
- id: ship
  content: git_ship, check until merged on main, report both landings to COO1
  status: pending
---

# Land q854, then guard the empty GIT_ASKPASS line with a regression test

Wait for q854 (RUS301's branch, PR #438) to reach main and fix it if the queue fails it. Then ship, on a fresh branch from main, a push_auth test that fails if anyone removes the queue git's empty GIT_ASKPASS line.

## Todos

- [ ] Check PR #438 until q854 is merged on main
- [ ] If q854 fails: find the cause, get the fix to RUS301 or ship it on my branch carrying RUS301's head
- [ ] git_start_task a fresh branch from main once q854 has landed
- [ ] Add the core.askPass regression test in push_auth.rs, without GIT_ASKPASS in the test's env
- [ ] Prove the test fails with the GIT_ASKPASS line removed and passes with it
- [ ] Add the changelog.d fragment
- [ ] fmt, clippy, file size and the whole crate's tests with the push rewrite unset
- [ ] git_ship, check until merged on main, report both landings to COO1

<!-- end of generated header: edit below -->

## Where things stand

q854 is RUS301's branch, `aura/queue-runner-stall-and-real-restart-rus301` (PR #438, head 9593776f). It carries the runner stall fix, RUS300's landed-run commit, an empty `GIT_ASKPASS` in `git_command` (`src/git.rs`), and a test setup, `apart_from_machine` in `tests/it/push_auth.rs`, that runs the push tests' git apart from the machine's own setup. The crate passes on that head here (214 unit tests and 87 `it` tests). At the time of writing the PR is still open and main is at d9f9a91, so q854 is under test. My own entry, q856, stays out of the queue.

## Phase 1: see q854 onto main

I will check every few minutes, with `sleep` in a `run_command` under its 300 s limit, until `gh pr view 438` shows merged and `git merge-base --is-ancestor origin/aura/queue-runner-stall-and-real-restart-rus301 origin/main` succeeds.

If the queue fails it, the PR gets a comment naming the failing tests. I read that comment, reproduce the failure in a scratch worktree of the branch with the `GIT_CONFIG_*` push rewrite unset, and fix the real cause there. COO1 asked me to fix it on RUS301's branch and queue it again. But the channel rules forbid pushing another agent's branch, and RUS301 is active (it pushed the last two commits). So I will first send RUS301 the cause and the fix through `send_to_agent`. If it doesn't take it up, I'll ship the fix from a fresh branch of mine that merges RUS301's head, so one queue entry carries everything, and tell COO1 which entry that is.

## Phase 2: the regression test

The test I wrote for q856 does not carry over as it was. On q854's test file, `integrator_on` gives git the `apart_from_machine` variables last, and those include `GIT_ASKPASS` set to an empty string. That alone disables every askpass program, so a test built on `integrator_on` would still pass with the product line removed. The new test has to take `GIT_ASKPASS` back out of the test's variables, so that only `git_command` can be what stops the program.

Once q854 is on main, I call `git_start_task` with "askpass regression test" for a fresh branch, then add one test to `repos/aura-harness/crates/exec/aura-exec-merge-queue/tests/it/push_auth.rs`:

- It is named `a_prompt_program_in_the_repos_config_is_never_run_and_the_queue_holds`. It builds the integrator with `integrator_on(&world, &server, None)`, sets an empty `credential.helper` in the hub's repo, and writes an executable script, mode 0755, that records its argument to a file and prints a username at once.
- It sets that script as the hub repo's `core.askPass`. That repo setting is not touched by the test's isolated home or by `GIT_CONFIG_NOSYSTEM`.
- It calls `.with_git_env(...)` again with `apart_from_machine(world.root.path())` minus the `GIT_ASKPASS` entry. `with_git_env` replaces the whole list, so `SSH_ASKPASS` stays empty and everything else stays isolated.
- It asserts that `push_access()` returns a hold with `LOGIN_EXPIRED`, that the excerpt contains "could not read Username", that the script's record file does not exist, and that the server saw no `Authorization` header.

The file goes from 236 lines to about 280, under the 500-line limit. A changelog fragment goes in `repos/aura-harness/changelog.d/<branch suffix>.md`, saying the queue's guarantee is now covered by a test.

## Checks before shipping

Run from `repos/aura-harness`, with the sandbox's `GIT_CONFIG_*` variables unset so the push tests run rather than skip:

- Comment out the `.env("GIT_ASKPASS", "")` line in `src/git.rs` and run `cargo test -p aura-exec-merge-queue --test it push_auth::`. The new test must fail, quickly, on "the prompt program was run". Then restore the line.
- Run `cargo test -p aura-exec-merge-queue` for the whole crate.
- Run `cargo fmt --all`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings` and `bash scripts/check_file_size.sh`.

Then `git_ship`, and I'll check until the entry shows merged on main. A queue failure gets fixed on that same branch and shipped again.

## Decisions

- If q854 fails, I hand the fix to RUS301 first rather than pushing its branch myself. If that stalls, I ship from my own branch carrying RUS301's head, which keeps the rule against pushing other agents' branches and still lands both fixes in one entry.
- The test takes `GIT_ASKPASS` out of the test's environment instead of changing `apart_from_machine`, so the other push tests keep their full isolation.
- q856's branch is left as it is: it won't be queued again, and its PR can be closed once q854 lands.
