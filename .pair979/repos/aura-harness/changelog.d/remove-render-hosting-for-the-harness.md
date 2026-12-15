### The harness is no longer hosted on Render

##### Removed

- `Dockerfile.render`, its `Dockerfile.render.dockerignore` and the
  `publish-ghcr.yml` workflow, which built that image, pushed it as
  `ghcr.io/cypher-asi/aura-harness` and called the Render service's
  deploy hook (`RENDER_HARNESS_DEPLOY_HOOK_URL`) on every push to `main`.
  The Render-hosted harness is retired; cloud nodes run on boxd machines
  with the binary from `scripts/build-cloud-binary.sh`.
- The "Hosted deployment (Render)" section of `docs/running.md`, with its
  `LOCAL_HARNESS_URL` pairing for aura-os. `Dockerfile` still builds a
  local image from the repo's top.
