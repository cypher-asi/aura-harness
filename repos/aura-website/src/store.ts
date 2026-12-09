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

/** The section a URL hash names (`#faq`), or HOME when it names none. */
export function sectionFromHash(hash: string): SectionId {
  const id = hash.replace(/^#\/?/, '').toLowerCase()
  return isSectionId(id) ? id : 'home'
}

function initialSection(): SectionId {
  return typeof window === 'undefined' ? 'home' : sectionFromHash(window.location.hash)
}

export const useSiteStore = create<SiteState>()((set) => ({
  section: initialSection(),
  menuTab: 'menu',
  selectSection: (section) => set({ section }),
  selectMenuTab: (menuTab) => set({ menuTab }),
}))
