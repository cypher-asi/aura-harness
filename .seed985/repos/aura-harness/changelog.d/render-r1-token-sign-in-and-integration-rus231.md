### Render Network: sign in with an access token

##### Added

- A Render Network integration (id `render-network`) under
  INTEGRATIONS. Paste a Render access token under Render Network >
  Connect…. Create it at render.x.io > Access Tokens with the Scenes,
  Jobs, Frames and Frame Outputs permissions, not All. The token is
  sealed with the other integration keys, or read from
  `RENDER_NETWORK_TOKEN`. It never reaches a cloud machine or an agent,
  and aura never asks for the OTOY password.
- Spending limits under Render Network > Settings: 25 credits per job,
  100 a month, 250 frames, the economy tier only, 2 GPUs, 11 GB minimum
  VRAM and Auto Approve off. A job is refused when its cost or the
  balance is unknown. A local spend ledger records each job and the agent
  that created it. A job aura created is cancelled once its reported cost
  passes 1.5 times the per-job limit.
- `render_network_estimate`: what a job would cost, from your
  OctaneBench score, the seconds a frame takes and the tier's rate.
- Render hasn't published its job API reference, so Test and Connect
  only check the token's shape and say it wasn't checked with Render.
  For now, estimating is the only Render Network tool agents get.
  Submitting, approving and cancelling jobs and reading the account are
  built and tested against a fake Render. They switch on once Render
  grants API access and a client for its API is added. Nothing billable
  can be submitted until then.
