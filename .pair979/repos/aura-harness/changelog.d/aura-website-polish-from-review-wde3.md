### The aura.ai website, polished

##### Changed

- `repos/aura-website`: each section is now its own page (`/`, `/faq`,
  ...), prerendered to static HTML at build time with its title,
  description, canonical address, Open Graph and Twitter card tags and a
  preview image (`public/og.png`). `npm run build` still writes the site to
  `dist/`; `vercel.json` serves it on Vercel. Old `#faq` links move to
  their path.
- The page is one fixed frame: the banner and the panels sit flush with
  square corners, and a long panel scrolls inside itself. The banner is
  shorter (270 px instead of 432 px on a 1440x900 screen), its tagline
  centred under the name, with a GitHub button in its corner. Tabs have a
  bottom border only.
- The site uses the app's own Geist Mono and Inter files, Geist Mono for
  the UI and Inter for prose, and the app's `#191919` background. Gray
  labels are 13 px and reach 4.77:1 contrast.
- HOME says the container image is coming soon instead of giving a pull
  command for the private image. The links panel drops Container and
  Discord and links X to @aura_asi. The DRAFT tags and notes are gone.
