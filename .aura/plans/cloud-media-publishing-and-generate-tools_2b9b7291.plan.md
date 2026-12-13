---
name: Cloud media publishing and generate_* tools
overview: 'Media made on a cloud member''s machine and media made by new generate_image / generate_video / generate_3d_model tools is kept in aura-api''s media store through the hub, signed in as the user, and plays on the desktop from an aura-media: link.'
created_at: 2026-12-13T02:50:15Z
author: 3924a0bd9d677711cdda984956421c5b0494aa8d15985e09514eccc52ab69e70
model: claude/claude-opus-5-5
machine: aura-rus904-3924
todos:
- id: node-part
  content: aura-node read-file-part route + NodeClient/CloudHub read_file_part, tests
  status: pending
- id: gen-api
  content: 'aura-exec-tools generation module: request bodies, SSE completion parsing, asset download, tests'
  status: pending
- id: app-tools
  content: aura-app generate_* local tools and cloud hub tools (publish_media, generate_*), tests
  status: pending
- id: docs-ship
  content: Docs (attachments.md generated media), changelog, checks, ship after branch 3
  status: pending
---

# Cloud media publishing and generate_* tools

Media made on a cloud member's machine and media made by new generate_image / generate_video / generate_3d_model tools is kept in aura-api's media store through the hub, signed in as the user, and plays on the desktop from an aura-media: link.

## Todos

- [ ] aura-node read-file-part route + NodeClient/CloudHub read_file_part, tests
- [ ] aura-exec-tools generation module: request bodies, SSE completion parsing, asset download, tests
- [ ] aura-app generate_* local tools and cloud hub tools (publish_media, generate_*), tests
- [ ] Docs (attachments.md generated media), changelog, checks, ship after branch 3

<!-- end of generated header: edit below -->

## How it works

The hub is the app that places a cloud member (the desktop app, or the user's cloud hub). It already runs tools for cloud members (`ChannelHubTools`) and holds the user's own zID sign-in, which both aura-gateway and aura-api accept. Machines and the hub hold no service key, so every call to aura-api or the gateway goes out from the hub with the user's own token.

- **Reading media off a machine.** aura-node gets `GET /api/read-file-part?path&offset&len`. It returns raw bytes, at most 4 MiB per call, with the file's whole size in `X-File-Size`. It uses the same sandbox resolver as `/api/read-file`. The hub reads `NodeClient::read_file_part` and `CloudHub::read_file_part`, part by part, into a temporary file in its data dir.
- **Publishing a cloud member's file.** `publish_media` becomes a hub tool for placed agents. The hub copies the file off the machine, publishes it with `UploadApi::publish_media` and moves the copy into its media cache under the new link. The desktop that published it then plays it without downloading it again.
- **Generating media.** `aura-exec-tools::generation::GenerationApi` calls aura-gateway's existing streaming routes with the zID token and reads the SSE stream until `completed` or `error`, with a timeout when the stream goes quiet. It then downloads the asset URL the gateway returns (https only, size-capped). The providers are the ones the gateway already uses: OpenAI GPT Image or Gemini for images, Veo 3.1 Fast by default or Seedance for video, and Tripo for image-to-3D.
- **The tools.** `generate_image`, `generate_video` and `generate_3d_model`:
  - A local member saves the result in its workspace under `generated/`.
  - A cloud member's call runs on the hub.
  - Either way the result is published to the media store, and the tool returns the `aura-media:` link.
  - If publishing fails, the local file still stands and the tool says why.

## Decisions

- No new aura-api or gateway routes, and no service keys.
- The generate tools need no new capability gate. They stay unclassified for the mode gate, so outside Agent mode they are refused like any network tool.
- A cloud member's generated file is not written back to its machine. The link is what the user plays.
