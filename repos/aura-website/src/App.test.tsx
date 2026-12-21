// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { App } from './App'
import { AURA_ART } from './art'
import { SECTIONS, sectionPath } from './sections'
import { useSiteStore } from './store'

// React only batches updates in act() when it knows it runs in a test.
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let container: HTMLDivElement
let root: Root

function query<T extends Element>(selector: string): T {
  const found = container.querySelector<T>(selector)
  if (!found) throw new Error(`nothing matches ${selector}`)
  return found
}

function panelTitle(): string {
  return query('.panel--section .panel__title').textContent ?? ''
}

beforeEach(() => {
  useSiteStore.setState({ section: 'home', menuTab: 'menu' })
  window.history.replaceState(null, '', '/')
  container = document.createElement('div')
  document.body.append(container)
  root = createRoot(container)
  act(() => root.render(<App />))
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

describe('App', () => {
  it('draws the banner, the menu, the section and the links', () => {
    expect(query('.banner').textContent).toContain('agentic harness for swarm super intelligence')
    for (const section of SECTIONS) {
      expect(query(`a[href="${sectionPath(section.id)}"] .row__name`).textContent).toBe(
        section.label,
      )
    }
    expect(panelTitle()).toBe('HOME')
    const links = query('[aria-label="Links"]').innerHTML
    expect(links).toContain('https://github.com/cypher-asi/aura-harness/releases')
    expect(links).toContain('https://x.com/aura_asi')
    expect(links).not.toContain('Discord')
  })

  it('credits A CYPHER COMPANY at the foot of the links panel, opening cypher.net in a new tab', () => {
    const foot = query('[aria-label="Links"] > .panel__foot')
    expect(foot.previousElementSibling?.className).toBe('panel__body')
    expect(foot.nextElementSibling).toBeNull()
    const credit = query<HTMLAnchorElement>('[aria-label="Links"] .panel__foot a')
    expect(credit.textContent).toBe('A CYPHER COMPANY')
    expect(credit.getAttribute('href')).toBe('https://cypher.net')
    expect(credit.getAttribute('target')).toBe('_blank')
    expect(credit.getAttribute('rel')).toBe('noopener noreferrer')
  })

  it('has one GitHub call to action in the banner', () => {
    const cta = query<HTMLAnchorElement>('.banner .button')
    expect(cta.href).toBe('https://github.com/cypher-asi/aura-harness')
    expect(cta.textContent).toContain('GitHub')
  })

  it('switches the middle panel when a menu item is chosen', () => {
    act(() => query<HTMLAnchorElement>('a[href="/faq"]').click())
    expect(useSiteStore.getState().section).toBe('faq')
    expect(window.location.pathname).toBe('/faq')
    expect(document.title).toBe('FAQ · AURA')
    expect(panelTitle()).toBe('FAQ')
    expect(query('.prose').textContent).toContain('Do I need an account?')
    expect(query('a[aria-current="page"]').getAttribute('href')).toBe('/faq')
  })

  it('follows the back button', () => {
    act(() => query<HTMLAnchorElement>('a[href="/philosophy"]').click())
    act(() => {
      window.history.replaceState(null, '', '/features')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })
    expect(panelTitle()).toBe('FEATURES')
  })

  it('carries no draft markers in any section', () => {
    for (const section of SECTIONS) {
      act(() => query<HTMLAnchorElement>(`a[href="${sectionPath(section.id)}"]`).click())
      expect(container.textContent?.toLowerCase()).not.toContain('draft')
      expect(container.textContent?.toLowerCase()).not.toContain('placeholder')
    }
  })

  it('shows the docs index on the DOCS tab', () => {
    act(() => query<HTMLButtonElement>('#menu-tab-docs').click())
    expect(useSiteStore.getState().menuTab).toBe('docs')
    expect(query('[role="tabpanel"]').textContent).toContain('Architecture')
    const kit = query('[role="tabpanel"] a[href="/docs/ui-kit"]')
    expect(kit.textContent).toContain('UI Kit')
    expect(query('[role=tabpanel] li:last-child a')).toBe(kit)
    expect(kit.querySelector('svg path')).not.toBeNull()
    expect(kit.getAttribute('target')).not.toBe('_blank')
    expect(query('#menu-tab-docs').getAttribute('aria-selected')).toBe('true')
  })
})

describe('AURA_ART', () => {
  it('is six rows of the same width', () => {
    const rows = AURA_ART.split('\n')
    expect(rows).toHaveLength(6)
    expect(new Set(rows.map((row) => [...row].length)).size).toBe(1)
  })
})
