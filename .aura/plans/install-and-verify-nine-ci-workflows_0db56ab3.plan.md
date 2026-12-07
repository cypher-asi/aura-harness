---
name: Install and verify nine CI workflows
overview: Use an isolated checkout of current main and existing authorized local Git access. Leave the primary checkout unchanged.
created_at: 2026-12-07T03:27:00Z
author: 135492d5cf308a2351d5ca3422c54100cc0a8411a5aa58f95d03eb49d4652afe
machine: local
todos:
- id: access
  content: Check fresh main and configured local access from an isolated checkout.
  status: pending
  phase: Install
- id: install
  content: Validate the nine workflow copies and submit the branch to the merge queue.
  status: pending
  phase: Install
- id: verify
  content: Verify all nine on remote main or record the precise blocker.
  status: pending
  phase: Verify
---

# Install and verify nine CI workflows

Use an isolated checkout of current main and existing authorized local Git access. Leave the primary checkout unchanged.

## Todos

- [ ] Check fresh main and configured local access from an isolated checkout.
- [ ] Validate the nine workflow copies and submit the branch to the merge queue.
- [ ] Verify all nine on remote main or record the precise blocker.

<!-- end of generated header: edit below -->

## Starting evidence
ENG40 found five differing workflows and four missing at `aa0a7f6`. The agent GitHub App lacks workflow-write permission; that result does not establish whether the local Git identity has access.

## Install and verify
Compare each YAML file in `.github/ci-workflows/` with its counterpart in `.github/workflows/` on freshly fetched main. If installation is needed, use the copy behavior of `scripts/install-ci-workflows.sh` on a fresh task branch. Confirm only the intended workflow paths change and all nine blobs match before pushing with an already configured authorized identity. Do not inspect secret values or request additional scopes.

Use the merge queue and respect required checks. After merge, fetch main again and compare all nine blob IDs. If blocked, report the exact failing operation, sanitized error, and whether a branch or PR exists; distinguish missing permissions from connectivity or check failures.
