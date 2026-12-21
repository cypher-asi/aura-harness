/**
 * The server side of the build: each section's page as HTML, and the tags
 * of its <head>. scripts/prerender.mjs writes them into dist/ after
 * `vite build --ssr` has bundled this file.
 */
import { createElement, StrictMode } from 'react'
import { renderToString } from 'react-dom/server'
import { App } from './App'
import { Kit } from './kit/Kit'
import { KIT_PATH, SITE_URL, X_HANDLE } from './links'
export { markdown, json } from './kit/data'
import { SECTIONS, sectionInfo, sectionPath, type SectionId } from './sections'
import { useSiteStore } from './store'

export { SECTIONS, sectionPath }

/** The preview image, public/og.png. */
export const OG_IMAGE = { path: '/og.png', width: 1200, height: 630 }

/** The page's markup with `section` shown, as the browser's first render makes it. */
export function render(section: SectionId): string {
  useSiteStore.setState({ section, menuTab: 'menu' })
  return renderToString(createElement(StrictMode, null, createElement(App)))
}

/** The page's address on the site. */
export function pageUrl(section: SectionId): string {
  return `${SITE_URL}${sectionPath(section)}`
}

/** robots.txt: every crawler may read every page, and the sitemap's address. */
export function robots(): string {
  return `User-agent: *\nAllow: /\n\nSitemap: ${SITE_URL}/sitemap.xml\n`
}

function escapeHtml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
}

/** Title, description, canonical address, Open Graph and Twitter card tags. */
export function head(section: SectionId): string {
  const { title, description } = sectionInfo(section)
  return metadata(title, description, pageUrl(section))
}

export const kitUrl = `${SITE_URL}${KIT_PATH}`

export function renderKit(): string {
  return renderToString(createElement(StrictMode, null, createElement(Kit)))
}

export function kitHead(): string {
  return metadata('UI Kit · AURA', 'Explore the Aura UI Kit and download its documentation and design tokens.', kitUrl)
}

function metadata(title: string, description: string, url: string): string {
  const image = `${SITE_URL}${OG_IMAGE.path}`
  const alt = 'AURA in block letters: agentic harness for swarm super intelligence'
  const tags: [string, string, string][] = [
    ['name', 'description', description],
    ['property', 'og:type', 'website'],
    ['property', 'og:site_name', 'AURA'],
    ['property', 'og:title', title],
    ['property', 'og:description', description],
    ['property', 'og:url', url],
    ['property', 'og:image', image],
    ['property', 'og:image:width', `${OG_IMAGE.width}`],
    ['property', 'og:image:height', `${OG_IMAGE.height}`],
    ['property', 'og:image:alt', alt],
    ['name', 'twitter:card', 'summary_large_image'],
    ['name', 'twitter:site', X_HANDLE],
    ['name', 'twitter:title', title],
    ['name', 'twitter:description', description],
    ['name', 'twitter:image', image],
    ['name', 'twitter:image:alt', alt],
  ]
  return [
    `<title>${escapeHtml(title)}</title>`,
    `<link rel="canonical" href="${escapeHtml(url)}" />`,
    ...tags.map(([key, name, content]) => `<meta ${key}="${name}" content="${escapeHtml(content)}" />`),
  ].join('\n    ')
}
