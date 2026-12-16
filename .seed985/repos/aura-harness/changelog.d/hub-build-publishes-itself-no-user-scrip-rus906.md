### The cloud hub runs the members' build, and sleeps when you come home

##### Changed

- Flipping a coordinator to the cloud has aura-api make your cloud hub
  run the cloud build your members run, the record they fetch it by
  (`CloudHub::hub_build_source`). A hub on another build is refreshed
  onto it and a sleeping one is woken, on the coordinator's console.
  The quiet refresh is gone.
- Flipping the last cloud coordinator home puts the cloud hub to sleep
  until a coordinator moves to the cloud again.
- `aura cloud activate` names the cloud build this computer adopted.
- `.github/ci-workflows/hub-build.yml` is removed: no hub build is
  published, so there is nothing to install for it
  (`docs/aura-in-the-cloud.md` C32 says why the hub was a separate build
  and why it isn't any more).
