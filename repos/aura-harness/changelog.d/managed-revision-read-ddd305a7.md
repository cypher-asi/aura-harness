### Managed sign-in recovery after a connection interruption

##### Fixed

- Aura retries a temporarily interrupted model revision lookup once so the next manual attempt can use the current VM revision. It never replays the failed turn or retries an access denial.
