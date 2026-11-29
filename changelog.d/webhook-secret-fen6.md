### A webhook's secret, shown once

##### Added

- A workflow started by a webhook shows its URL and secret on the
  ignition's settings when the secret is made, with a button to copy it
  and a warning that it won't be shown again, as only its hash is kept.
  A stored graph that gains a webhook has its secret made then.
- "Regenerate secret" on the ignition's settings makes a new secret and
  shows it once; the old one stops opening the webhook.
