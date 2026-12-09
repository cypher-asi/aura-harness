# aura-website

The aura.ai website, in the Aura app's look: one framed page that never
scrolls. A banner with "AURA" in block letters and a GitHub button on
top; under it, flush, three panels: the menu (MENU and DOCS tabs), the
section chosen in the menu (HOME, FAQ, FEATURES, PRICING, PHILOSOPHY) and
the links, whose foot credits A CYPHER COMPANY (cypher.net). A panel whose
content is longer scrolls inside itself. Each
section is its own page (`/`, `/faq`, ...), prerendered to static HTML.

It is a project of this repo like the others (`docs/monorepo.md`, 10.7d),
but an npm project, not a Cargo workspace.

## Running

You need Node 22.12 or newer (CI uses 24).

```sh
npm ci            # install, exactly as package-lock.json says
npm run dev       # dev server with hot reload, http://localhost:5173
npm run build     # type-check, then the prerendered static site in dist/
npm run preview   # serve dist/, http://localhost:4173
```

## Checks

```sh
npm run typecheck # tsc -b, strict
npm run lint      # oxlint, warnings fail
npm test          # vitest: the store, the page in happy-dom, the prerender
npm run check     # all of the above and the build
```

The merge queue runs them for every change under `repos/aura-website/`
(`.aura/queue-check.sh`: `npm ci`, typecheck, lint and build in the build
check, `npm test` in the test check), and so does CI
(`.github/workflows/website.yml`). The changelog entry of a change here
goes in `repos/aura-harness/changelog.d/` for now (`docs/monorepo.md`,
10.7d).

## Layout of the code

| Path | What it is |
|---|---|
| `src/store.ts` | The zustand store: the section shown and the menu's tab; `useSite` reads it |
| `src/sections.ts` | The sections, in menu order, with each page's path, title and description |
| `src/links.ts` | The site's address and every outside link: the links panel and the DOCS tab |
| `src/art.ts` | "AURA" in the ANSI Shadow figlet font |
| `src/components/` | The banner, the panels, tabs and link rows |
| `src/content/` | One file per section |
| `src/entry-server.ts` | The prerender's side of the app: a page's HTML and its head tags |
| `scripts/prerender.mjs` | Writes the prerendered pages and `sitemap.xml` into `dist/` |
| `scripts/og.html` | The link preview image's source; `public/og.png` is its render |
| `src/fonts/` | The app's Geist Mono and Inter, as woff2, with their licences |
| `src/styles/tokens.css` | The style guide's `--aura-*` tokens, copied as-is, then the site's overrides |
| `src/styles/fonts.css`, `app.css`, `panels.css`, `prose.css` | The faces; the page and banner; panels, tabs and rows; the sections' text |

## Choices

- **Vite, React 19, TypeScript, zustand**, from the current `create-vite`
  react-ts template, which lints with oxlint (kept; `--deny-warnings`).
  Tests are vitest, with happy-dom for the page.
- **Prerendered pages, no router.** `npm run build` builds the browser
  bundle, then `src/entry-server.ts` for Node (`vite build --ssr`), and
  `scripts/prerender.mjs` renders every section into `dist/`:
  `index.html` (HOME, also `404.html`) and `faq.html`, `features.html`,
  ... Each page has the section's text in its HTML and its own title,
  description, canonical address and Open Graph and Twitter card tags,
  with `public/og.png` as the preview image. The browser takes over the
  markup (`hydrateRoot`). The section lives in the store; the menu's links
  push the section's path, and the page follows the back button. An old
  hash link (`/#faq`) moves to its path.
- **Hosting**: Vercel, with `vercel.json`: `npm run build`, output
  `dist/`, `cleanUrls` so `/faq` serves `faq.html`. `vite preview` serves
  the same paths. `SITE_URL` in `src/links.ts` (`https://aura.ai`) is the
  address canonical links and the preview image use.
- **Look**: the Aura style guide, `repos/zui/docs/styleguide.md`. Its
  section 10 `:root` block of `--aura-*` custom properties is copied
  as-is into `src/styles/tokens.css`, and every rule reads from it:
  the guide's `#191919` page and panels (the app's own background, the cyber theme in
  `repos/aura-harness/crates/ui/aura-ui-widgets/src/themes/cyber.rs`),
  `#242424` cards and code, `#2e2e2e` hover, `#383838` the selected row,
  1 px `#5a5a5a` lines, the `#01f4cb` accent (with `#191919` ink on it)
  only for the shown tab, status, focus and the GitHub button, 150 ms
  ease-out on colour and fills. Copy the block again when the guide
  changes. After it, the site overrides four things: a `#181818` page and
  panel background, a shade darker than the app's; square corners
  everywhere; a muted gray of `#858585` (4.81:1 on the page; the guide's
  `#808080` is 4.496:1, under WCAG AA) and 13 px labels. The theme colour
  in `index.html`, the favicon and `scripts/og.html` use `#181818` too.
- **Tabs** are drawn as the app's "bottom border" tab style: no box, a
  line under each tab, the shown tab's in the accent.
- **Type**: the app's own font files, `GeistMono-Regular.ttf` and
  `Inter-Regular.ttf` from `aura-desktop/assets/fonts`, as woff2 in
  `src/fonts/` (SIL OFL). As in the app, Geist Mono sets the UI (labels,
  tabs, rows, titles, the banner) and Inter the prose; regular weight
  only. They are self-hosted, so the page makes no third-party requests.
- **Focus**: the app has no focus ring; the site uses the guide's web
  one, a 1 px accent outline 2 px out.
- **Layout**: one frame 18 px (`--aura-page-gap`) from every screen edge,
  the same at the top and the bottom; the banner and the panels sit flush
  inside it, split by single lines. The page never scrolls; each panel's
  body does. The banner is 30% of the screen's height (200 to 300 px);
  the name sits in its middle and the tagline is centred between the
  name's bottom and the banner's. The side panels are 24% wide, as the
  app's columns are. Under 900 px the frame is 12 px from the edges, the
  panels stack (menu, section, links), the menu and links turn into rows
  of chips and the section takes the room left. On a screen under 560 px
  tall (a phone on its side) the page scrolls as a document instead.

## Still to fill

- **Copy**: the PRICING, FAQ and PHILOSOPHY wording is waiting for the
  final text. The plan names and prices are z-billing's plan table.
- **Download**: HOME points to the GitHub releases page
  (`https://github.com/cypher-asi/aura-harness/releases`), which has no
  release yet, and gives the build-from-source steps meanwhile. The
  container image (`ghcr.io/cypher-asi/aura-harness`) is private, so the
  site says it is coming soon; add it back once it is public.
