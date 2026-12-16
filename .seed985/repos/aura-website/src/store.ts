import { useSyncExternalStore } from 'react'
import { create } from 'zustand'
import { isSectionId, type SectionId } from './sections'

/** The tabs of the left panel: the site's sections, or the docs index. */
export type MenuTab = 'menu' | 'docs'

export interface SiteState {
  /** The section the middle panel shows. */
  section: SectionId
  /** The tab the left panel shows. */
  menuTab: MenuTab
  selectSection: (section: SectionId) => void
  selectMenuTab: (tab: MenuTab) => void
}

/** The section a URL path names (`/faq`, `/faq/`), or HOME when it names none. */
export function sectionFromPath(path: string): SectionId {
  const id = path.replace(/^\/+|\/+$/g, '').toLowerCase()
  return isSectionId(id) ? id : 'home'
}

/**
 * The section an old hash link names (`#faq`, `#/faq`), or `null`. The
 * site used hash URLs before its pages were prerendered.
 */
export function sectionFromHash(hash: string): SectionId | null {
  const id = hash.replace(/^#\/?/, '').toLowerCase()
  return isSectionId(id) ? id : null
}

// The first render follows the path only, as the prerendered page did, so
// hydration matches; an old hash link is followed after it (App).
function initialSection(): SectionId {
  return typeof window === 'undefined' ? 'home' : sectionFromPath(window.location.pathname)
}

export const useSiteStore = create<SiteState>()((set) => ({
  section: initialSection(),
  menuTab: 'menu',
  selectSection: (section) => set({ section }),
  selectMenuTab: (menuTab) => set({ menuTab }),
}))

/**
 * Reads the store in a component. Unlike `useSiteStore(selector)`, whose
 * server snapshot is the store's initial state, this reads the current
 * state on the server too, so the prerender (which sets the section
 * before each page) renders the section it set. In the browser the
 * hydrating render reads the state the store started with, from the path,
 * which is the section the page was prerendered with.
 */
export function useSite<T>(selector: (state: SiteState) => T): T {
  const read = () => selector(useSiteStore.getState())
  return useSyncExternalStore(useSiteStore.subscribe, read, read)
}
