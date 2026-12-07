---
name: Install Render CLI for n3o
overview: Install and verify the official CLI in n3o’s user-local bin directory without logging in or changing Render services.
created_at: 2026-12-07T00:33:31Z
author: a8253f6339db6905637067ab9b2372d2df3144c4108b4ea47d8d62970a04ca18
machine: local
todos:
- id: release
  content: Identify the matching official release and verify the download.
  status: completed
  phase: Install
- id: verify
  content: Install under n3o’s home and verify the exact command and version.
  status: pending
  phase: Install
---

# Install Render CLI for n3o

Install and verify the official CLI in n3o’s user-local bin directory without logging in or changing Render services.

## Todos

- [x] Identify the matching official release and verify the download.
- [ ] Install under n3o’s home and verify the exact command and version.

<!-- end of generated header: edit below -->

## User-local installation
Render’s documentation points to `render-oss/cli` for official releases. Confirm the terminal runs as n3o, check the host architecture and existing command, and select the matching stable release. Verify the downloaded asset against its published digest before installing it at `~/.local/bin/render`. Preserve any unrelated executable at that path.

## Offline verification
Run the installed binary with `--version` and check whether the terminal resolves `render` to it. Report the exact working invocation and version. Do not use sudo, modify repository files, log in, or run service commands.
