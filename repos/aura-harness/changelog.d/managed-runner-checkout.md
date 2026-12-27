### Managed runner checkout on cloud images

##### Fixed

- A managed runner can now stage its checkout when the cloud image links
  `/workspace` to `/var/lib/aura-workspaces/current`. The node verifies the
  physical Git paths, origin, target, repository identity and lease before
  the runner can take ownership.
