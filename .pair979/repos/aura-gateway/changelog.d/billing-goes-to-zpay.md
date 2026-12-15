### Billing goes to zpay at zpay.zero.tech

##### Changed

- Credit checks, usage debits and the `/v1/billing/*` routes go to zpay,
  the billing service, at `https://zpay.zero.tech` unless `ZPAY_URL`
  names another deployment. Set `ZPAY_API_KEY` to zpay's service key;
  the old billing service's settings are gone, and a gateway configured
  with only those doesn't start.
