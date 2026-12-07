### Private chat attachment delivery

##### Fixed

- Assignments and forwarded messages can deliver selected uploads into another agent’s checkout. A sender cannot forward a file merely by guessing its workspace path.
- New uploads require a private Vercel Blob store on the hub. Failed uploads no longer silently send a text-only message. See `docs/attachments.md` for setup and recovery.
