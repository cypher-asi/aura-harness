### Desktop cloud startup

##### Fixed

- The desktop sets the hub owner before starting the build provider. If zID restoration finishes late, the owner change lets the provider try again. Only an authorized attempt consumes the once-per-launch slot, even when startup and restoration overlap. Provisioning failures still fall back to pushed builds.
