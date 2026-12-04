---
name: 'Land q853: stop the queue''s git from running askpass programs'
overview: 'Take over RUS301''s runner stall branch, merge it onto current main, and fix the real cause of the push_auth failure. The cause: the queue''s git still runs askpass programs from its environment, and the no-token test depended on the machine''s credential setup. Then ship it to the merge queue with the whole aura-exec-merge-queue test binary passing.'
created_at: 2026-12-04T00:01:55Z
author: 115d43bb4b030cc4f2f55b29ca9d0624fd8824ebd897fabea33b91214652375f
model: claude/claude-opus-5-5
machine: aura-rus303-115d
todos:
- id: merge
  content: Merge origin/aura/queue-runner-stall-and-real-restart-rus301 into the task branch (on main)
  status: pending
- id: askpass
  content: Set GIT_ASKPASS="" in git_command in src/git.rs with a why-comment
  status: pending
- id: test-helper
  content: 'No-token push_auth test: clear helpers with an empty credential.helper instead of --unset'
  status: pending
- id: test-askpass
  content: 'Add push_auth test: a core.askPass program is never run and the queue holds'
  status: pending
- id: changelog
  content: Add changelog.d entry for the branch
  status: pending
- id: verify
  content: fmt, clippy, file size, full crate tests unsandboxed, and push_auth with a blocking SSH_ASKPASS
  status: pending
- id: ship
  content: git_ship and report the cause to COO1
  status: pending
---

# Land q853: stop the queue's git from running askpass programs

Take over RUS301's runner stall branch, merge it onto current main, and fix the real cause of the push_auth failure. The cause: the queue's git still runs askpass programs from its environment, and the no-token test depended on the machine's credential setup. Then ship it to the merge queue with the whole aura-exec-merge-queue test binary passing.

## Todos

- [ ] Merge origin/aura/queue-runner-stall-and-real-restart-rus301 into the task branch (on main)
- [ ] Set GIT_ASKPASS="" in git_command in src/git.rs with a why-comment
- [ ] No-token push_auth test: clear helpers with an empty credential.helper instead of --unset
- [ ] Add push_auth test: a core.askPass program is never run and the queue holds
- [ ] Add changelog.d entry for the branch
- [ ] fmt, clippy, file size, full crate tests unsandboxed, and push_auth with a blocking SSH_ASKPASS
- [ ] git_ship and report the cause to COO1

<!-- end of generated header: edit below -->

## What the failure really is

`push_auth::without_a_token_git_cant_sign_in_and_the_queue_holds_saying_so` calls `GitIntegrator::push_access()` directly. That runs a dry-run push from `check_push_access` in `src/integrate/access.rs`. RUS301's lease and restart changes are not on that path: the branch only adds `landing_commit` to `src/git.rs` and touches nothing in the push or credential code. On this machine the branch's whole `it` binary passes, 87 of 87 in 4.8 s, once the agent sandbox's `pushInsteadOf` rewrite is removed. With the rewrite in place the test skips. Main passes too.

The test depends on the environment, and it shows a real product bug. `git_command` in `src/git.rs` sets `GIT_TERMINAL_PROMPT=0`, but that setting only turns off the terminal prompt. Git still runs `GIT_ASKPASS`, `core.askPass` or `SSH_ASKPASS` when it needs a username. I reproduced this here: with `SSH_ASKPASS` pointing at a script that never answers, git called it with "Username for 'http://127.0.0.1:46661'" and hung. After the 5-minute `GIT_TIMEOUT`, `check_push_access` gets an error and returns `None`. That is q853's symptom exactly: the test runs past 60 s, then panics at line 169 with "the login is missing". When an askpass program or a machine-wide credential helper does answer, git sends that login, the server refuses it, and git says "Authentication failed". That is q851's symptom: it failed at line 176 after 6 s. q848 passed in between because its run happened not to meet a prompt. So the cause is the queue runner's environment, not RUS301's code. The real fix belongs in the product, and the test also needs to stop relying on the machine's git setup.

The same hang would hit production. On a hub with no `gh` token, an askpass dialog nobody answers would stall each remote git call of the queue for 5 minutes, and the queue would never hold saying the sign-in is missing.

## The fix

- In `git_command` (`repos/aura-harness/crates/exec/aura-exec-merge-queue/src/git.rs`), also set `GIT_ASKPASS` to an empty string. Git's `git_prompt` checks `GIT_ASKPASS` first, then `core.askPass`, then `SSH_ASKPASS`. An empty value that is set still wins over the other two and turns askpass off, so git falls through to the disabled terminal prompt and fails at once with "could not read Username ... terminal prompts disabled". The queue's own token helper is a credential helper, so it is not affected. A comment will say why: the queue must never wait for a person.
- In `tests/it/push_auth.rs`, the no-token test now runs `git config credential.helper ""` in place of `--unset credential.helper`. An empty helper value resets the helper list, which also clears any helper the machine's global or system config names. That makes the test's own premise ("with no helper it can't ask anyone") true on every machine. The assertions stay exactly as they are; nothing is loosened. Production keeps leaving a no-token queue to the user's helpers, as `credentials.rs` says it should.
- A new test in `push_auth.rs` sets the repo's `core.askPass` to a script that records being asked and answers at once. It asserts that the push check holds with LOGIN_EXPIRED, that the excerpt says "could not read Username", and that the script was never run. Without the `git.rs` fix it fails fast (git uses the script, gets "Authentication failed", and the record file exists), so it does not hang the suite.

## Branch handling

I will not push RUS301's branch, since rules forbid pushing other agents' branches. My task branch `aura/land-the-runner-stall-fix-q853-rus303` already sits on current main (d9f9a91). I will merge `origin/aura/queue-runner-stall-and-real-restart-rus301` into it, which is a clean merge (checked with `git merge-tree`). That keeps both of its commits (RUS300's hub fix and RUS301's stall fix) and brings them up to date with main. Then I add the fix and ship this branch, and its PR replaces #438 / q853. PR #440 (q851) changes neither `src/git.rs` nor `push_auth.rs`, so this fix cannot conflict with it, and q851 passes once it merges main after this lands.

A changelog entry goes in `repos/aura-harness/changelog.d/land-the-runner-stall-fix-q853-rus303.md`.

## Verification

Run these from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-exec-merge-queue`, with the `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_*` and `GIT_CONFIG_VALUE_*` variables unset so the push_auth tests really run rather than skip.
- `cargo test -p aura-exec-merge-queue --test it push_auth::`, run once more with `SSH_ASKPASS` set to a script that blocks. This proves the hang is gone, where before it ran past 5 minutes. Run it under a `timeout` so a regression can't wedge the shell.

Then `git_ship`.

## Decisions

- The queue's git turns off askpass for every command, not only for pushes, because none of them may wait on a person. `GCM_INTERACTIVE` and other helper-specific settings are left alone: they could not be checked here, and the test now clears helpers itself.
- One leftover to note but not fix here: when `GIT_TIMEOUT` kills git, its `git-remote-http` children are orphaned, because `kill_on_drop` kills only the direct child. With askpass off, the known way to reach that is gone.
