### Managed runner checkout on cloud images

##### Fixed

- A managed runner can now stage its checkout when the cloud image links
  `/workspace` to `/var/lib/aura-workspaces/current`. The node verifies the
  physical Git paths, origin, target, repository identity and lease before
  the runner can take ownership.
- A desktop now reconnects automatically if Git confirms the handoff before
  the standby runner can answer its first status request. The desktop keeps
  the same process and lease epoch and saves Cloud after verification.
- Reconnecting accepts a renewal by the same live owner at the same epoch.
  A desktop that closed before it could save Cloud checks for an existing
  owner on startup. It reconnects without preparing another runner.
