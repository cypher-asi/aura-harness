### zID sign-ins are taken again: the zauth issuer default is live zauth's

##### Fixed

- `ZAUTH_ISSUER` defaults to `https://zauth.zero.tech`, the `iss` live
  zauth's access tokens carry, instead of `https://zid.zero.tech`. With
  the old default every zID sign-in was checked as an aura-api token and
  refused with `401 Key ID 'key_epoch_0' not found in JWKS`, so no paid
  request reached billing. A deployment that sets `ZAUTH_ISSUER` to
  `https://zid.zero.tech` must delete it (or set the new value).
