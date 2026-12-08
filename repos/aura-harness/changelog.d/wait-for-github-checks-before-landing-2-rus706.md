The merge queue now waits for GitHub checks on the tested PR head before pushing the target, including for batched landings. Pending or failed GitHub CI no longer counts as a locally green merge.
