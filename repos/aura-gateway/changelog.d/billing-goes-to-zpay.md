### Billing goes to zpay at zpay.zero.tech

##### Changed

- Credit checks, usage debits and the `/v1/billing/*` routes go to zpay,
  the billing service, at `https://zpay.zero.tech` unless `ZPAY_URL`
  names another deployment. `Z_BILLING_URL` and `Z_BILLING_API_KEY` are
  gone: set `ZPAY_API_KEY` to zpay's service key instead. A gateway
  still configured with only the old names doesn't start.
