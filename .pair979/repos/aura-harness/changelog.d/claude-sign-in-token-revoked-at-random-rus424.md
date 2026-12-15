### Claude plan sign-ins stop being revoked in a cascade

##### Fixed

- Members no longer all stop at once, held on "OAuth access token has
  been revoked", until the user signs in again. One member's refused
  call used to throw away the current token of every Claude and
  ChatGPT account and refresh it; each refresh revoked the token the
  cloud machines were still sending for up to 2 minutes, their calls
  were refused, and every refusal asked for another refresh. Now a
  refused call refreshes only the token it was sent with; a cloud
  machine's refusal, which names no token, first asks Claude whether
  the current token works (one check per minute for a burst); and every
  new token reaches the machines' plan secrets as soon as it is kept,
  with a 30-second sync for tokens another aura process refreshed.
- Members held on a refused sign-in carry on by themselves once the
  plan's tokens are renewed (by any aura process) or found working,
  after the cloud machines have them, instead of waiting for a manual
  retry or a 15-minute probe.
