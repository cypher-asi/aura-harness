### `AURA_GATEWAY_URL` and `AURA_GATEWAY_JWT`

##### Changed

- The harness finds the Aura gateway (formerly aura-router) through
  `AURA_GATEWAY_URL` and signs in to it with `AURA_GATEWAY_JWT`. The old
  `AURA_ROUTER_URL` and `AURA_ROUTER_JWT` still work; when both are set,
  the new name wins. A blank value counts as unset. The default URL is
  unchanged, and messages and docs name the new variables. Cloud
  machines refuse both JWT names, so neither reaches a machine's
  environment.
