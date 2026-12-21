// Prerenders every section to static HTML after `vite build` and
// `vite build --ssr src/entry-server.tsx --outDir dist-ssr`:
// dist/index.html is HOME, dist/<section>.html the others (served at
// /<section>: vercel.json's cleanUrls, and vite preview), each with its own
// title, description, canonical address and preview tags. dist/404.html is
// HOME too: the app shows HOME for a path it does not know. Also writes
// dist/sitemap.xml and dist/robots.txt, then removes the server bundle.
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const site = join(dirname(fileURLToPath(import.meta.url)), '..')
const dist = join(site, 'dist')
const ssr = join(site, 'dist-ssr')

const server = await import(pathToFileURL(join(ssr, 'entry-server.js')).href)
const template = await readFile(join(dist, 'index.html'), 'utf8')

const HEAD = /<!-- head:start[\s\S]*?<!-- head:end -->/
const ROOT = '<div id="root"></div>'
if (!HEAD.test(template) || !template.includes(ROOT)) {
  throw new Error('dist/index.html lacks the head markers or the empty #root')
}

for (const { id } of server.SECTIONS) {
  const html = template
    .replace(HEAD, () => server.head(id))
    .replace(ROOT, () => `<div id="root">${server.render(id)}</div>`)
  const files = id === 'home' ? ['index.html', '404.html'] : [`${id}.html`]
  for (const file of files) {
    await writeFile(join(dist, file), html)
    console.log(`prerendered ${server.sectionPath(id)} -> dist/${file}`)
  }
}

const docs = join(dist, 'docs')
await mkdir(docs, { recursive: true })
const kit = template
  .replace(HEAD, () => server.kitHead())
  .replace(ROOT, () => `<div id="root">${server.renderKit()}</div>`)
await writeFile(join(docs, 'ui-kit.html'), kit)
await writeFile(join(docs, 'aura-ui-kit.md'), server.markdown)
await writeFile(join(docs, 'aura-tokens.json'), server.json)

const urls = [...server.SECTIONS.map(({ id }) => server.pageUrl(id)), server.kitUrl]
  .map((url) => `  <url><loc>${url}</loc></url>`)
await writeFile(
  join(dist, 'sitemap.xml'),
  `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls.join('\n')}\n</urlset>\n`,
)
await writeFile(join(dist, 'robots.txt'), server.robots())

await rm(ssr, { recursive: true, force: true })
