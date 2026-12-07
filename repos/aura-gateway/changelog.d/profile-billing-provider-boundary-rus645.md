### Profile billing gateway

##### Changed

- Credentialed billing calls no longer follow redirects or expose upstream diagnostics. Profile distinguishes unsupported operations from a missing payment customer.
- A two-user loopback test exercises the desktop session client through the gateway against a synthetic provider.
