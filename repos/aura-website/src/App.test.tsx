// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { App } from './App'
import { AURA_ART } from './art'
import { SECTIONS } from './sections'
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
  window.location.hash = ''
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
      expect(query(`a[href="#${section.id}"] .row__name`).textContent).toBe(section.label)
    }
    expect(panelTitle()).toBe('HOME')
    expect(query('[aria-label="Links"]').innerHTML).toContain(
      'https://github.com/cypher-asi/aura-harness/releases',
    )
  })

  it('switches the middle panel when a menu item is chosen', () => {
    act(() => query<HTMLAnchorElement>('a[href="#faq"]').click())
    expect(useSiteStore.getState().section).toBe('faq')
    expect(panelTitle()).toBe('FAQ')
    expect(query('.prose').textContent).toContain('Do I need an account?')
    expect(query('a[aria-current="page"]').getAttribute('href')).toBe('#faq')
  })

  it('follows the URL hash', () => {
    act(() => {
      window.location.hash = '#philosophy'
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })
    expect(panelTitle()).toBe('PHILOSOPHY')
  })

  it('marks pricing as a draft', () => {
    act(() => query<HTMLAnchorElement>('a[href="#pricing"]').click())
    expect(query('.draft').textContent).toContain('DRAFT')
  })

  it('shows the docs index on the DOCS tab', () => {
    act(() => query<HTMLButtonElement>('#menu-tab-docs').click())
    expect(useSiteStore.getState().menuTab).toBe('docs')
    expect(query('[role="tabpanel"]').textContent).toContain('Architecture')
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
