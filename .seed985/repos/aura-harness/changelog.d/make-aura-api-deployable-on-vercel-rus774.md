### aura-api has no default address

##### Changed

- `AURA_API_URL` has no default: aura-api is now a Vercel deployment
  whose domain is only known once it exists, and the old
  `https://aura-api.onrender.com` default is gone. Set it to that
  deployment's domain (`repos/aura-api/README.md`, "Deploying on
  Vercel"); unset, the app logs it and keeps attachments on this
  computer.
- On Vercel, aura-api keeps files of at most 4 MiB (images stay at
  3.75 MiB); a bigger attachment stays on this computer and the message
  still goes.
