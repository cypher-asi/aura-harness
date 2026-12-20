### Cloud turns recover when an open stream misses the ending

##### Fixed

- After 30 seconds without progress, Aura checks the same run without restarting or cancelling it. It distinguishes active runs from unverified status and recovers a missed reply only when the node confirms the run is gone and the record contains a new reply.
