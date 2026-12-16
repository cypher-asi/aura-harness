### Cloud agents' preview links open from anywhere, behind a token

##### Added

- A cloud agent's `publish_port` now gives a public HTTPS link you can
  open from your own machine: `https://<proxy domain>/?aura_preview=<token>`.
  The app opens a named boxd proxy for it with the key it already has,
  and the HOST tab lists it with the agent that published it; a click
  opens it.
- The proxy reaches a gate the agent's node runs for the link, never the
  app itself. The gate refuses any request without the link's 256-bit
  token with a 401 that never reaches the app. You never log in or type
  anything: the token is part of the link, in the HOST tab and in the
  link the agent shares, and the 401 never raises a browser login
  prompt. The first visit trades the token for an HttpOnly, Secure,
  SameSite=Lax cookie kept 30 days, so a reload or bookmark keeps
  working, and drops it from the address bar; a bearer token or `X-Aura-Preview` header works
  too. Only the token's hash is kept on the gate, the app never sees the
  token, and no log carries it.
- Links carry WebSockets and server-sent events (Vite's hot reload
  included). A dev server sees a `localhost` request, so its host check
  passes, and its redirects to `localhost` point back at the link.
- A link goes when the agent unpublishes it, when its port stops
  answering for about 15 seconds, when the node restarts, and when the
  machine is recalled, destroyed or replaced. While the machine sleeps
  the HOST tab says its links return when it wakes.

Restart the app to pick this up; cloud machines take the new node build
at their next claim.
