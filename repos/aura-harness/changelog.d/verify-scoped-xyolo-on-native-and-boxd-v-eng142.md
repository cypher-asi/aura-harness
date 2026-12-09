### Scoped XYOLO verified on a boxd guest and in a disposable Linux system

##### Changed

- `docs/xyolo-verification.md` records the checklist runs. Every manual check passed on a live boxd VM and in a fresh disposable container. The doc also lists what is still not run: a native placement on the owner's own computer and the owner-run fresh-VM fixture.
- The owner-run boxd fixture now uses boxd's key from Aura's integrations, the one cloud mode creates machines with. No separate key or test org is needed. The doc says why it must run on the hub's computer and how to load that key without printing it.
