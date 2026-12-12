### README: aura-gateway takes the zID token; zpay is what still refuses it

##### Changed

- "Signing in" says that aura-gateway now accepts the zID (zauth) token
  and sends it on to zpay for credit checks and debits, and that zpay
  not yet accepting a user's zauth token is what still refuses billed
  gateway calls (`403`) and Profile › Billing.
