### z-billing: cost telemetry comes from aura-gateway

##### Changed

- Cost telemetry (the `cost_observability` usage metadata sent on to
  Mixpanel) is taken only from the service named `aura-gateway`, the
  gateway's new name.
- A `SERVICE_API_KEYS` entry for the gateway must be named
  `aura-gateway:usage=<key>`; rename the gateway's entry, or its usage is
  recorded under the old service name and its cost telemetry is dropped.
