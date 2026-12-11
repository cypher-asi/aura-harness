### A full aura build in the cloud build sandbox is tested

##### Tests

- `the_systemd_jail_builds_aura` (ignored; run on a boxd machine) builds
  this checkout's aura through the build provider's publisher in the
  systemd sandbox, from cold: toolchain and crates fetched, the build
  offline as `aura-build`, the record attested, and the binary run. Main
  built in 24 minutes on a 4-vCPU machine.
