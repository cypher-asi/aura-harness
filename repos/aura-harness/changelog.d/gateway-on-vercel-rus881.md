### The gateway is gateway.aura.ai

##### Changed

- The default gateway URL is `https://gateway.aura.ai`, served by the
  Vercel project aura-gateway. Set `AURA_GATEWAY_URL` to use another.
- Only `AURA_GATEWAY_URL` and `AURA_GATEWAY_JWT` are read: the old `AURA_ROUTER_URL` and `AURA_ROUTER_JWT` names no longer work, so rename them if you set them.
- The reply footer, `/cost`, retry notices and the model selector's cloud
  group (`Cloud (aura-gateway)`) say aura-gateway.
