### Legacy desktop startup regression

##### Added

- `scripts/legacy-startup.sh` replays a fleet bootstrap response through the pre-migration client's authenticated work probe, checking readiness after cleanup and slot disposal on failure. It uses only mock infrastructure.
