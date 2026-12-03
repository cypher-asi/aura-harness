### Cloud starts no longer queue up behind a cloud binary that can't work

##### Fixed

- When the cloud binary (`~/.aura/cloud/bin/aura`) was older than the
  app, every cloud member launched together waited at `aura-base:
  another agent's start is building it`, then built a base image of its
  own, about two minutes each, only to be refused the same way. The
  binary is now asked its node protocol on this computer before any
  builder is made, and a binary a base build refused is refused at once
  for every start after it until the file changes, so those members
  fail in seconds instead of one after another.
- A member whose start failed because of the cloud binary now waits for
  that binary to change instead of retrying every 10 minutes and
  failing for good after 6 tries. Its work stays queued, it starts by
  itself once the binary is new, and its note says so, naming the log
  while Aura rebuilds the binary. Coordinators see it as
  `held: cloud binary`.

##### Changed

- Aura rebuilds the cloud binary with `scripts/build-cloud-binary.sh`
  as soon as the cloud hub starts when the binary is older than the
  app, and when a base build refuses the binary, once per app build,
  instead of waiting for a turn to read it. It never rebuilds over the
  app's own executable.
- A start whose base image is already built no longer reads the cloud
  binary.
