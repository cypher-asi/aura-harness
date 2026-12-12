### `AURA_GATEWAY_URL` and `AURA_GATEWAY_JWT`

##### Changed

- The harness finds the Aura gateway through `AURA_GATEWAY_URL` and
  signs in to it with `AURA_GATEWAY_JWT`. A blank value counts as unset.
  Messages and docs name these variables. Cloud machines refuse the JWT,
  so it never reaches a machine's environment.
