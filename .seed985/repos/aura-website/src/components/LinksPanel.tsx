import { CYPHER_URL, SITE_LINKS } from '../links'
import { LinkList } from './LinkList'
import { Panel } from './Panel'

/** The right panel: where Aura lives outside this site, and who makes it. */
export function LinksPanel() {
  return (
    <Panel
      className="panel--links"
      label="Links"
      fact={`${SITE_LINKS.length}`}
      bar={<h2 className="panel__title">LINKS</h2>}
      foot={
        <a className="credit" href={CYPHER_URL} target="_blank" rel="noopener noreferrer">
          A CYPHER COMPANY
        </a>
      }
    >
      <LinkList links={SITE_LINKS} />
    </Panel>
  )
}
