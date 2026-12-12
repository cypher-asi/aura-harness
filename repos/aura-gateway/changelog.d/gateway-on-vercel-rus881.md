### The gateway runs on Vercel, at gateway.aura.ai

##### Added

- The gateway deploys as the Vercel project `aura-gateway`, served at
  `https://gateway.aura.ai`: one Vercel Function on Vercel's Rust runtime
  (`crates/vercel`, `api/aura-gateway-vercel.rs`, `vercel.json`), built
  and deployed on each push to `main` that changes the gateway. Answers
  stream as before, the invocation stays open until the billing and usage
  records a request started are sent, and the guest rate limit takes the
  client address Vercel's edge sets. README, "Deploying on Vercel", has
  the setup and the limits (4.5 MB requests, 800 s per request).
- `S3_REGION`, `S3_ACCESS_KEY_ID` and `S3_SECRET_ACCESS_KEY` name the
  image bucket's region and credentials, read before `AWS_REGION` and the
  AWS default chain (Vercel reserves the `AWS_*` names).

##### Changed

- The gateway reports itself to z-billing as `aura-gateway`
  (`X-Service-Name`), and its cost estimates carry the pricing source
  `aura-gateway-static-2026-09-02`. A per-service key for it in
  z-billing's `SERVICE_API_KEYS` must be named `aura-gateway`.
- A missing required setting stops the gateway with an error naming it
  instead of a panic, and the watermark for generated images is built in
  (`WATERMARK_PATH` still overrides it).
