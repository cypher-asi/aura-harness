import { afterEach, describe, expect, it } from 'vitest'
import { head, render, robots } from './entry-server'
import { SECTIONS, sectionInfo } from './sections'
import { useSiteStore } from './store'

afterEach(() => {
  useSiteStore.setState({ section: 'home', menuTab: 'menu' })
})

describe('prerender', () => {
  it('renders each page with its own section shown and chosen in the menu', () => {
    for (const { id, label } of SECTIONS) {
      const html = render(id)
      expect(html).toContain(`<h2 class="panel__title">${label}</h2>`)
      expect(html).toMatch(new RegExp(`aria-current="page"[^>]*>.*?${label}<`))
    }
  })

  it('puts the section text in the HTML, with no draft markers', () => {
    expect(render('faq')).toContain('Do I need an account?')
    for (const { id } of SECTIONS) {
      expect(render(id).toLowerCase()).not.toContain('draft')
      expect(head(id).toLowerCase()).not.toContain('draft')
    }
  })

  it('gives each page its title, description, address and preview card', () => {
    const tags = head('pricing')
    expect(tags).toContain(`<title>${sectionInfo('pricing').title}</title>`)
    expect(tags).toContain('<link rel="canonical" href="https://aura.ai/pricing" />')
    expect(tags).toContain('<meta property="og:image" content="https://aura.ai/og.png" />')
    expect(tags).toContain('<meta name="twitter:card" content="summary_large_image" />')
    expect(tags).toContain('<meta name="twitter:site" content="@aura_asi" />')
    expect(head('home')).toContain('<meta property="og:url" content="https://aura.ai/" />')
  })

  it('lets every crawler in and points it to the sitemap', () => {
    expect(robots()).toBe('User-agent: *\nAllow: /\n\nSitemap: https://aura.ai/sitemap.xml\n')
  })
})
