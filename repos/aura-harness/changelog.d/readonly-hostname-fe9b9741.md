### Allow read-only hostname probes in autonomous sessions

The default autonomous command policy now accepts `hostname` and `hostname && git rev-parse --verify HEAD` without granting permission to change the hostname.
