### Accept the live ZID issuer for media

Aura API now expects `https://zauth.zero.tech` by default, matching the gateway. This fixes HTTP 401 on media publication and retrieval with current ZID tokens. An explicit `ZAUTH_ISSUER` still takes precedence.
