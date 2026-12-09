import { describe, expect, it } from 'vitest'
import { SECTIONS, isSectionId, sectionLabel, sectionPath } from './sections'
import { sectionFromHash, sectionFromPath, useSiteStore } from './store'

describe('sectionFromPath', () => {
  it('reads a section from the path, in any case and with an optional slash', () => {
    expect(sectionFromPath('/faq')).toBe('faq')
    expect(sectionFromPath('/PRICING/')).toBe('pricing')
  })

  it('falls back to home for the root or an unknown path', () => {
    expect(sectionFromPath('/')).toBe('home')
    expect(sectionFromPath('/nope')).toBe('home')
  })
})

describe('sectionFromHash', () => {
  it('reads an old hash link, in any case and with an optional slash', () => {
    expect(sectionFromHash('#faq')).toBe('faq')
    expect(sectionFromHash('#/PRICING')).toBe('pricing')
  })

  it('names nothing for an empty or unknown hash', () => {
    expect(sectionFromHash('')).toBeNull()
    expect(sectionFromHash('#nope')).toBeNull()
  })
})

describe('sections', () => {
  it('lists the menu in the agreed order', () => {
    expect(SECTIONS.map((section) => section.label)).toEqual([
      'HOME',
      'FAQ',
      'FEATURES',
      'PRICING',
      'PHILOSOPHY',
    ])
  })

  it('knows its ids and labels', () => {
    expect(isSectionId('philosophy')).toBe(true)
    expect(isSectionId('blog')).toBe(false)
    expect(sectionLabel('features')).toBe('FEATURES')
    expect(sectionPath('home')).toBe('/')
    expect(sectionPath('faq')).toBe('/faq')
  })
})

describe('useSiteStore', () => {
  it('starts on home with the menu tab open', () => {
    const state = useSiteStore.getState()
    expect(state.section).toBe('home')
    expect(state.menuTab).toBe('menu')
  })

  it('switches the section and the menu tab', () => {
    useSiteStore.getState().selectSection('pricing')
    useSiteStore.getState().selectMenuTab('docs')
    const state = useSiteStore.getState()
    expect(state.section).toBe('pricing')
    expect(state.menuTab).toBe('docs')
  })
})
