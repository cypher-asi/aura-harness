### Cloud builds of two caches no longer break their shared toolchain

##### Fixed

- The build sandbox's fetch step installs the toolchain under a lock:
  two builds on one machine installing at once (two caches, or the
  sandbox tests run together) left the shared rustup home half
  installed, and both builds failed.

##### Tests

- `the_systemd_jail_builds_aura` (ignored; run on a boxd machine) builds
  this checkout's aura through the build provider's publisher in the
  systemd sandbox, from cold: toolchain and crates fetched, the build
  offline as `aura-build`, the record attested, and the binary run. Main
  built in 24 minutes on a 4-vCPU machine.
