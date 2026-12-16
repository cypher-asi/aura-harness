### Checkpoint secret scan no longer flags `task-...` branch names

The checkpoint's secret scan matched its token prefixes anywhere in a word, so a branch name such as `task-todos-not-updating-when-completed-2` read as an `sk-` API key and flagged `docs/merge-queue-reliability.md`. Each prefix now has to start at a word boundary, as GitHub's push protection requires. Real keys after `=`, a quote or a space are still flagged.
