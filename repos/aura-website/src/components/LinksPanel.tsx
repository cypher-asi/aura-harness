import { SITE_LINKS } from '../links'
import { LinkList } from './LinkList'
import { Panel } from './Panel'

/** The right panel: where Aura lives outside this site. */
export function LinksPanel() {
  return (
    <Panel
      className="panel--links"
      label="Links"
      fact={`${SITE_LINKS.length}`}
      bar={<h2 className="panel__title">LINKS</h2>}
    >
      <LinkList links={SITE_LINKS} />
    </Panel>
  )
}
