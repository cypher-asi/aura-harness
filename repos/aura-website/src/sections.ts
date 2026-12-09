/** The site's sections, in menu order. */
export const SECTIONS = [
  { id: 'home', label: 'HOME' },
  { id: 'faq', label: 'FAQ' },
  { id: 'features', label: 'FEATURES' },
  { id: 'pricing', label: 'PRICING' },
  { id: 'philosophy', label: 'PHILOSOPHY' },
] as const

export type SectionId = (typeof SECTIONS)[number]['id']

export function isSectionId(value: string): value is SectionId {
  return SECTIONS.some((section) => section.id === value)
}

export function sectionLabel(id: SectionId): string {
  return SECTIONS.find((section) => section.id === id)?.label ?? id.toUpperCase()
}
