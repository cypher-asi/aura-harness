### Managed VM start cancellation

##### Changed

- Cancelling a managed start before its first turn uses only that start’s fresh claim, never a machine found by name. If the API cannot confirm cancellation, the harness does not fall back to name-only deletion; retained capacity needs reconciliation.
