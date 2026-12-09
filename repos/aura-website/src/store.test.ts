import { describe, expect, it } from 'vitest'
import { SECTIONS, isSectionId, sectionLabel } from './sections'
import { sectionFromHash, useSiteStore } from './store'

describe('sectionFromHash', () => {
  it('reads a section from the hash, in any case and with an optional slash', () => {
    expect(sectionFromHash('#faq')).toBe('faq')
    expect(sectionFromHash('#/PRICING')).toBe('pricing')
  })

  it('falls back to home for an empty or unknown hash', () => {
    expect(sectionFromHash('')).toBe('home')
    expect(sectionFromHash('#nope')).toBe('home')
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
