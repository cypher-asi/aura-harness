---
name: Verify and install GitHub CI workflows
overview: Compare the supported templates with current main, then install only through the documented permission path.
created_at: 2026-12-06T21:04:56Z
author: d2babafe2f413c9123fa3fa11195d647e0612756aae141436a89ea010211c7f4
machine: local
todos:
- id: verify
  content: 'Compared all nine template counterparts at origin/main aa0a7f6: five differ in size, four absent.'
  status: completed
  phase: Verification
- id: inspect
  content: 'PR lookup and installer preview cancelled: command runner rejected both before execution.'
  status: cancelled
  phase: Verification
- id: report
  content: Identified maintainer command and post-merge verification; no workflow changes to ship.
  status: completed
  phase: Handoff
---

# Verify and install GitHub CI workflows

Compare the supported templates with current main, then install only through the documented permission path.

## Todos

- [x] Compared all nine template counterparts at origin/main aa0a7f6: five differ in size, four absent.
- [-] PR lookup and installer preview cancelled: command runner rejected both before execution.
- [x] Identified maintainer command and post-merge verification; no workflow changes to ship.

<!-- end of generated header: edit below -->

## Verify the remote state
Use an isolated worktree based on freshly fetched `origin/main`. Record the commit and compare each YAML blob in `.github/ci-workflows/` with its counterpart in `.github/workflows/`. Check whether an install PR already exists before requesting any action.

## Respect workflow permissions
`scripts/install-ci-workflows.sh` documents that the agent App cannot push workflow files. If main already matches, report success without a push. If an install PR exists, verify its diff and checks and report the remaining merge action. Otherwise preview the installer in the isolated worktree without confirming its push, and give an authorized maintainer the exact command `bash scripts/install-ci-workflows.sh` to open the PR. Do not substitute personal credentials or bypass required checks. After a permitted merge, repeat the blob comparison against fetched main.
