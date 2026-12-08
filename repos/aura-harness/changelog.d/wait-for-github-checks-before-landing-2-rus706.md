### Wait for GitHub checks before landing

- The merge queue waits for external checks on the tested PR revision before pushing the target, including for batched landings. Pending or failed GitHub CI no longer counts as a locally green merge.
