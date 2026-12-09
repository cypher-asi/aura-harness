/** The site's sections, in menu order, each with the page it is prerendered to. */
export const SECTIONS = [
  {
    id: 'home',
    label: 'HOME',
    title: 'AURA · agentic harness for swarm super intelligence',
    description:
      'Aura is an open-source runtime where many AI agents plan, build and ship together, each one auditable step by step.',
  },
  {
    id: 'faq',
    label: 'FAQ',
    title: 'FAQ · AURA',
    description:
      'What Aura is, whether you need an account, what a swarm means here, how agents are kept safe and where it runs.',
  },
  {
    id: 'features',
    label: 'FEATURES',
    title: 'Features · AURA',
    description:
      'Swarms in channels, a built-in merge queue, the gate model router, an audit log per agent, and one kernel for every action.',
  },
  {
    id: 'pricing',
    label: 'PRICING',
    title: 'Pricing · AURA',
    description:
      'The harness is free and open source. Cloud models through Aura are paid in Z credits, with plans from free to $200 a month.',
  },
  {
    id: 'philosophy',
    label: 'PHILOSOPHY',
    title: 'Philosophy · AURA',
    description:
      'Every agent keeps its own audit log, every action goes through its kernel, and the wire API is the contract.',
  },
] as const

export type SectionId = (typeof SECTIONS)[number]['id']
export type Section = (typeof SECTIONS)[number]

export function isSectionId(value: string): value is SectionId {
  return SECTIONS.some((section) => section.id === value)
}

export function sectionInfo(id: SectionId): Section {
  // Every SectionId is one of SECTIONS' ids, so the find always succeeds.
  return SECTIONS.find((section) => section.id === id) ?? SECTIONS[0]
}

export function sectionLabel(id: SectionId): string {
  return sectionInfo(id).label
}

/** The path a section's page lives at: `/` for HOME, `/faq` and so on. */
export function sectionPath(id: SectionId): string {
  return id === 'home' ? '/' : `/${id}`
}
