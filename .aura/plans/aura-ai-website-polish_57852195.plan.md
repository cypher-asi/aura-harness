---
name: aura.ai website polish
overview: 'Fix WDE2''s review items and the user''s feedback on repos/aura-website: app-exact colors and fonts, a flush fixed-page layout with in-panel scrolling, a shorter banner with a GitHub button, honest download text, real links, and prerendered pages with meta tags and a preview image.'
created_at: 2026-12-09T06:53:57Z
author: b86b9567711453cc9bed5465fad7594b390c78eeb761455ff5c88c22e8bf82a0
model: claude/claude-opus-5-5
machine: aura-wde3-b86b
todos:
- id: look
  content: Fonts from the app, radius 0, contrast and label size, bottom-border tabs
  status: pending
- id: layout
  content: Flush fixed-page layout, in-panel scroll, shorter banner with centered tagline and GitHub button, mobile stacking
  status: pending
- id: content
  content: Coming-soon container line, X link, drop Discord and Container
  status: pending
- id: prerender
  content: Path routing, SSR prerender, meta tags, OG image, vercel.json
  status: pending
- id: verify
  content: Tests, lint, build, screenshots at 1440 and 390, post in channel, ship
  status: pending
---

# aura.ai website polish

Fix WDE2's review items and the user's feedback on repos/aura-website: app-exact colors and fonts, a flush fixed-page layout with in-panel scrolling, a shorter banner with a GitHub button, honest download text, real links, and prerendered pages with meta tags and a preview image.

## Todos

- [ ] Fonts from the app, radius 0, contrast and label size, bottom-border tabs
- [ ] Flush fixed-page layout, in-panel scroll, shorter banner with centered tagline and GitHub button, mobile stacking
- [ ] Coming-soon container line, X link, drop Discord and Container
- [ ] Path routing, SSR prerender, meta tags, OG image, vercel.json
- [ ] Tests, lint, build, screenshots at 1440 and 390, post in channel, ship

<!-- end of generated header: edit below -->

## Look
- Background stays `#191919`: the app's default (cyber) theme background, `repos/aura-harness/crates/ui/aura-ui-widgets/src/themes/cyber.rs` (`BLACK`), which `aura-desktop` clears its window with.
- Fonts are the app's own files: `GeistMono-Regular.ttf` and `Inter-Regular.ttf` from `aura-desktop/assets/fonts`, compressed to woff2 into `src/fonts/` with their OFL licences; `@fontsource` goes. Roles follow the app: Geist Mono for all UI (tabs, rows, labels, banner), Inter only for prose.
- Radius 0 everywhere (site override block after the copied tokens).
- Muted gray `#808080` (4.45:1) becomes `#858585` (4.77:1) on the site; the 12px labels become 13px.
- Tabs: no box, only a bottom border; the shown tab's bottom border is the accent.

## Layout
- One outer frame, 18px from every screen edge (top gap equals bottom gap). Inside, the banner and the three panels sit flush, divided by single 1px lines; no gaps.
- The page is fixed (`100dvh`, no page scroll); each panel body scrolls on its own.
- Banner: about 30vh on desktop (270px at 1440x900 instead of 432px). Grid rows `1fr auto 1fr`: the art is centered, the tagline centered in the space between the art's bottom and the banner's bottom.
- A filled accent "GET STARTED ON GITHUB" button in the banner's top-right corner ("GITHUB" on phones).
- Under 900px: panels stack; the menu and links become wrapping chip rows, the section panel takes the rest and scrolls.

## Content
- HOME: the docker pull line becomes "container image coming soon"; build from source stays.
- Links: Container and Discord rows removed; X points to https://x.com/aura_asi. Placeholder-row support goes.

## Prerender
- Sections move from hash URLs to paths (`/`, `/faq`, ...), with old `#faq` links redirected. Client navigation uses `pushState`; the app hydrates.
- `npm run build` = `tsc -b && vite build && vite build --ssr src/entry-server.tsx && node scripts/prerender.mjs`, writing `dist/index.html` and `dist/<section>/index.html` with the rendered markup, title, description, canonical, Open Graph and Twitter tags. `vercel.json` sets `trailingSlash: false`.
- `public/og.png` (1200x630) made from `scripts/og.html` in the site's look.

## Decisions
- Site origin assumed `https://aura.ai` for canonical and og:image URLs (one constant).
- Path URLs instead of hash URLs, so each section gets its own preview.
