# aura-website

The aura.ai website: one page in the Aura app's look. A wide bordered
banner with "AURA" in block letters on top; under it three panels, the
menu (MENU and DOCS tabs), the section chosen in the menu (HOME, FAQ,
FEATURES, PRICING, PHILOSOPHY) and the links.

It is a project of this repo like the others (`docs/monorepo.md`, 10.7d),
but an npm project, not a Cargo workspace.

## Running

You need Node 22.12 or newer (CI uses 24).

```sh
npm ci            # install, exactly as package-lock.json says
npm run dev       # dev server with hot reload, http://localhost:5173
npm run build     # type-check, then the static site in dist/
npm run preview   # serve dist/, http://localhost:4173
```

## Checks

```sh
npm run typecheck # tsc -b, strict
npm run lint      # oxlint, warnings fail
npm test          # vitest: the store, and the page rendered in happy-dom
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
| `src/store.ts` | The zustand store: the section shown and the menu's tab |
| `src/sections.ts` | The sections, in menu order |
| `src/links.ts` | Every outside link: the links panel and the DOCS tab |
| `src/art.ts` | "AURA" in the ANSI Shadow figlet font |
| `src/components/` | The banner, the panels, tabs and link rows |
| `src/content/` | One file per section |
| `src/styles/tokens.css` | The style guide's `--aura-*` tokens, copied as-is |
| `src/styles/app.css`, `panels.css`, `prose.css` | The page and banner; panels, tabs and rows; the sections' text |

## Choices

- **Vite, React 19, TypeScript, zustand**, from the current `create-vite`
  react-ts template, which lints with oxlint (kept; `--deny-warnings`).
  Tests are vitest, with happy-dom for the page.
- **No router.** The section lives in the store; the menu's links set the
  URL hash (`#faq`), and the page follows it, so links, reloads and the
  back button work without one.
- **Look**: the Aura style guide, `repos/zui/docs/styleguide.md`. Its
  section 10 `:root` block of `--aura-*` custom properties is copied
  as-is into `src/styles/tokens.css`, and every rule reads from it:
  `#191919` page and panels, `#242424` cards and code, `#2e2e2e` hover,
  `#383838` the selected row, 1 px `#5a5a5a` panel lines with 4 px
  corners, the `#01f4cb` accent (with `#191919` ink on it) only for the
  shown tab, status, the DRAFT tag and focus, 150 ms ease-out on colour
  and fills. Copy the block again when the guide changes.
- **Type**: Geist Mono for labels, tabs, titles, meta and the banner;
  Inter for prose and list names; regular weight only, hierarchy from the
  grays and capitals. Both are self-hosted from `@fontsource` (SIL OFL),
  so the page makes no third-party requests.
- **Focus**: the app has no focus ring; the site uses the guide's web
  one, a 1 px accent outline 2 px out.
- **Layout**: 18 px (`--aura-page-gap`) at every screen edge and
  between panels. The banner is 16:9, capped at half the screen's height
  so the panels start in the bottom half. The side panels are 24% wide,
  as the app's columns are. Under 900 px the panels stack (menu,
  section, links) and the banner turns 2:1; its letters scale with it
  (container query units).
- **Placeholders** are marked on the page with a DRAFT tag where the copy
  is a guess.

## Placeholders still to fill

- **Pricing**: the plan names and prices are z-billing's plan table
  (Mortal free, Pro $20, Crusader $60, Sage $200 a month); what each plan
  includes is a guess. Marked DRAFT.
- **FAQ**: written from the harness's docs, not reviewed. Marked DRAFT.
- **Philosophy**: the opening paragraph is new copy; the four principles
  are the harness README's. Marked DRAFT.
- **Links with no address yet**: X and Discord show as "soon" rows with
  no link (`src/links.ts`, `href: null`). The repo names neither.
- **Download**: HOME points to the GitHub releases page
  (`https://github.com/cypher-asi/aura-harness/releases`), which has no
  release yet, and gives the build-from-source steps and the GHCR image
  meanwhile. Update it once releases are published.
- **Hosting**: none set up. `dist/` is a static site for any static host.
