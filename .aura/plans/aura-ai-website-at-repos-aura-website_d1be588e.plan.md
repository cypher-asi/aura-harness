---
name: aura.ai website at repos/aura-website
overview: A Vite + React + TypeScript + zustand site in repos/aura-website with the app's dark graphite look, an ASCII AURA banner, a three-column menu/content/links layout, and wiring into the queue, CI, CODEOWNERS and the monorepo docs.
created_at: 2026-12-09T06:04:47Z
author: 1743ccb0702e275c18158edf9b0279a9c126cec4bcfdce2de5de561c05fdfca3
model: claude/claude-opus-5-5
machine: aura-fen23-1743
todos:
- id: scaffold
  content: Scaffold repos/aura-website (Vite react-ts, zustand, vitest, oxlint), tokens.css
  status: pending
- id: ui
  content: Banner, menu, section and links panels; section content from the docs; responsive stacking
  status: pending
- id: tests
  content: Store tests and a render smoke test
  status: pending
- id: wiring
  content: queue-check.sh, CI workflow, CODEOWNERS, README table, monorepo.md, changelog fragment
  status: pending
- id: ship
  content: Run checks, preview, git_ship
  status: pending
---

# aura.ai website at repos/aura-website

A Vite + React + TypeScript + zustand site in repos/aura-website with the app's dark graphite look, an ASCII AURA banner, a three-column menu/content/links layout, and wiring into the queue, CI, CODEOWNERS and the monorepo docs.

## Todos

- [ ] Scaffold repos/aura-website (Vite react-ts, zustand, vitest, oxlint), tokens.css
- [ ] Banner, menu, section and links panels; section content from the docs; responsive stacking
- [ ] Store tests and a render smoke test
- [ ] queue-check.sh, CI workflow, CODEOWNERS, README table, monorepo.md, changelog fragment
- [ ] Run checks, preview, git_ship

<!-- end of generated header: edit below -->

## Stack
Vite 8 with the current `create-vite` react-ts template (React 19, TypeScript, oxlint as the template ships it), zustand for the selected section and menu tab, vitest for the store and a server-render smoke test. No router: the section lives in the store and is mirrored to the URL hash so links and back work.

## Look
The zui style guide (`repos/zui/docs/styleguide.md`) is not on main yet, so tokens come from the app's own `cyber` palette (`aura-ui-terminal/STYLEGUIDE.md`): background `#191919`, surfaces `#242424`, borders `#5a5a5a`, accent `#01f4cb`. They go in `src/styles/tokens.css` as custom properties, one file to swap when the zui guide lands.

## Layout
Equal page padding on all four sides; a 16:9-ish bordered banner with "AURA" in an ANSI Shadow block font; below it three bordered panels (menu with a MENU tab, the section, links). Below 900px the columns stack and the banner keeps its border and scales its text.

## Wiring
- `.aura/queue-check.sh`: a `website` project (`repos/aura-website`), checked with `npm ci`, typecheck, lint and build (build check) and vitest (test check); a note and skip when npm is missing.
- `.github/ci-workflows/website.yml` and its installed copy in `.github/workflows/`.
- CODEOWNERS, the top README's table, and a `docs/monorepo.md` section 10.7c.
- The changelog fragment goes in the harness's `changelog.d/`, since the changelog tool counts files under unknown `repos/` folders as the harness's.
