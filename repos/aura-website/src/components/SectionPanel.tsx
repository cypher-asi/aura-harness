import type { ReactNode } from 'react'
import { sectionLabel, type SectionId } from '../sections'
import { useSiteStore } from '../store'
import { Faq } from '../content/Faq'
import { Features } from '../content/Features'
import { Home } from '../content/Home'
import { Philosophy } from '../content/Philosophy'
import { Pricing } from '../content/Pricing'
import { Panel } from './Panel'

const CONTENT: Record<SectionId, () => ReactNode> = {
  home: Home,
  faq: Faq,
  features: Features,
  pricing: Pricing,
  philosophy: Philosophy,
}

/** The middle panel: the section chosen in the menu. */
export function SectionPanel() {
  const section = useSiteStore((state) => state.section)
  const Content = CONTENT[section]

  return (
    <Panel
      className="panel--section"
      label={sectionLabel(section)}
      fact={`/${section}`}
      bar={<h2 className="panel__title">{sectionLabel(section)}</h2>}
    >
      <article className="prose" key={section}>
        <Content />
      </article>
    </Panel>
  )
}
