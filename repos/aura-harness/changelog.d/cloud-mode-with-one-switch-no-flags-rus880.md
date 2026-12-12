### Cloud builds need no setting

##### Removed

- `AURA_BUILD_SOURCE` is gone. Every install gets its machines' aura
  build from the cloud (the build provider, else the runner's cache,
  pushed there once when missing), and a machine that can't fetch it
  still gets the per-machine upload, as before. Its `local` value only
  turned the push and the provider off, and a mistyped value broke the
  whole cloud configuration. `aura cloud status` no longer prints it.
