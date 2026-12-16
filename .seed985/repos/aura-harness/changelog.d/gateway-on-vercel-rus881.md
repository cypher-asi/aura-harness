### The gateway is gateway.aura.ai

##### Changed

- The default gateway URL is `https://gateway.aura.ai`, served by the
  Vercel project aura-gateway. Set `AURA_GATEWAY_URL` to use another.
- Only `AURA_GATEWAY_URL` and `AURA_GATEWAY_JWT` are read: the older
  alias names for them no longer work, so a `~/.aura/.env` that set the
  gateway under another name must use these.
- The reply footer, `/cost`, retry notices and the model selector's cloud
  group (`Cloud (aura-gateway)`) say aura-gateway.
