import { DOC_LINKS } from '../links'
import { SECTIONS } from '../sections'
import { useSiteStore, type MenuTab } from '../store'
import { LinkList } from './LinkList'
import { Panel } from './Panel'
import { Tabs, type TabItem } from './Tabs'
import { tabId, tabPanelId } from './tabIds'

const MENU_TABS: readonly TabItem<MenuTab>[] = [
  { id: 'menu', label: 'MENU' },
  { id: 'docs', label: 'DOCS' },
]

const ID_PREFIX = 'menu'

/** The left panel: the site's sections, and a docs index on its second tab. */
export function MenuPanel() {
  const menuTab = useSiteStore((state) => state.menuTab)
  const selectMenuTab = useSiteStore((state) => state.selectMenuTab)

  return (
    <Panel
      className="panel--menu"
      label="Navigation"
      fact={menuTab === 'menu' ? `${SECTIONS.length}` : `${DOC_LINKS.length}`}
      bar={
        <Tabs
          tabs={MENU_TABS}
          selected={menuTab}
          onSelect={selectMenuTab}
          label="Navigation"
          idPrefix={ID_PREFIX}
        />
      }
    >
      <div
        role="tabpanel"
        id={tabPanelId(ID_PREFIX, menuTab)}
        aria-labelledby={tabId(ID_PREFIX, menuTab)}
      >
        {menuTab === 'menu' ? <SectionMenu /> : <LinkList links={DOC_LINKS} />}
      </div>
    </Panel>
  )
}

function SectionMenu() {
  const section = useSiteStore((state) => state.section)
  const selectSection = useSiteStore((state) => state.selectSection)

  return (
    <nav aria-label="Sections">
      <ul className="rows">
        {SECTIONS.map((item) => {
          const current = item.id === section
          return (
            <li key={item.id}>
              <a
                className={current ? 'row row--selected' : 'row'}
                href={`#${item.id}`}
                aria-current={current ? 'page' : undefined}
                onClick={() => selectSection(item.id)}
              >
                <span className="row__icon" aria-hidden="true">
                  {current ? '›' : ''}
                </span>
                <span className="row__name">{item.label}</span>
              </a>
            </li>
          )
        })}
      </ul>
    </nav>
  )
}
