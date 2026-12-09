---
name: 'Website background #181818'
overview: 'Change the aura.ai site''s page background from #191919 to #181818 everywhere it is drawn, as a site override that leaves the copied style-guide tokens untouched.'
created_at: 2026-12-09T21:45:43Z
author: cf5976be6e4ca32d280b958cced9367630c136c5a5596ac93bc78cc74305e812
machine: local
todos:
- id: token
  content: 'Override --aura-bg to #181818 in tokens.css and update its comment and contrast figures'
  status: completed
- id: static
  content: 'Update theme-color, favicon fill and og.html background to #181818'
  status: completed
- id: og
  content: Re-render public/og.png if Playwright is available
  status: completed
- id: docs
  content: Update README Look section (and changelog.d if present)
  status: completed
- id: check
  content: 'Run typecheck, lint and tests; grep for stray #191919'
  status: completed
- id: ship
  content: Ship with git_ship
  status: in_progress
---

# Website background #181818

Change the aura.ai site's page background from #191919 to #181818 everywhere it is drawn, as a site override that leaves the copied style-guide tokens untouched.

## Todos

- [x] Override --aura-bg to #181818 in tokens.css and update its comment and contrast figures
- [x] Update theme-color, favicon fill and og.html background to #181818
- [x] Re-render public/og.png if Playwright is available
- [x] Update README Look section (and changelog.d if present)
- [x] Run typecheck, lint and tests; grep for stray #191919
- [~] Ship with git_ship

<!-- end of generated header: edit below -->

## How the background is set today

The site in `repos/aura-website` takes every colour from `--aura-bg` in `src/styles/tokens.css`. The page (`app.css`) and the panels (`panels.css`) both read it. That file has two `:root` blocks. The first is the style guide's block (`repos/zui/docs/styleguide.md` section 10), "copied as-is" and meant to be recopied when the guide changes. The second holds the site's own overrides (square corners, a lighter muted gray, 13 px labels). The same `#191919` is also hard-coded in four places outside the CSS: the `theme-color` meta in `index.html`, the favicon's fill in `public/favicon.svg`, the link-preview source `scripts/og.html`, and the README's Look section.

## The change

- In `src/styles/tokens.css`, add `--aura-bg: #181818;` to the second (overrides) `:root` block and leave the guide's copy unchanged, so recopying the guide doesn't undo it. Rewrite that block's comment: the background is now a site override, a shade darker than the app's `#191919`. Update the contrast figures for the new background, which I worked out from the WCAG formula: `#858585` is 4.81:1 and the guide's `#808080` is 4.50:1.
- Leave `--aura-on-accent` (`#191919` ink on the accent) as it is. It's text colour, not the background, and the guide owns it.
- Set `theme-color` in `index.html`, the favicon's fill in `public/favicon.svg` and the `body` background in `scripts/og.html` to `#181818`, so the browser chrome, tab icon and preview image match the page.
- Re-render `public/og.png` with the command in the header of `og.html` (`npx playwright screenshot --viewport-size=1200,630 scripts/og.html public/og.png`) if Playwright and a browser are available. If not, leave the old image in place: the one-shade difference doesn't show in a link preview. I'll say which happened in the report.
- In `README.md`, have the Look section list `#181818` as the page background and add it as the fourth override, with the new contrast figures.
- Add `repos/aura-website/changelog.d/<branch>.md`, but only if that folder exists. Otherwise skip it, following the repo convention.

## Checks

From `repos/aura-website`, run `npm run typecheck`, `npm run lint` and `npm test` (installing dependencies first if needed). None of the tests check this colour. Then grep the site for any `#191919` left over: the only remaining matches should be the on-accent ink and the comments that name the app's background.

## Decisions

- The colour lives in the overrides block, not the copied guide block, because that block exists to hold the site's departures from the guide.
- The favicon and preview image change along with the page, so the site stays one colour.
