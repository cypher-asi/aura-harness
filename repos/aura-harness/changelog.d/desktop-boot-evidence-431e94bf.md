### Desktop cloud starts identify the failed step

##### Fixed

- A denied release selection and a denied VM bootstrap now show which request failed. If the allocation result is uncertain, the desktop holds the assignment for manual retry instead of requesting another VM.
- Interrupted starts close the active boot step. Readiness and workspace errors give recovery guidance without showing private replies, and cleanup failures no longer hide the original task failure.
