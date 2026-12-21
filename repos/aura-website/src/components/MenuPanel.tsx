import { Icon } from './Icon'
import type { MouseEvent } from 'react'
import { DOC_LINKS } from '../links'
import { SECTIONS, sectionPath, type SectionId } from '../sections'
import { useSite, type MenuTab } from '../store'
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
  const menuTab = useSite((state) => state.menuTab)
  const selectMenuTab = useSite((state) => state.selectMenuTab)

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
  const section = useSite((state) => state.section)
  const selectSection = useSite((state) => state.selectSection)

  // A plain click stays on the page: push the section's path and show it.
  // A modified click (new tab, new window) is left to the browser.
  function open(event: MouseEvent<HTMLAnchorElement>, id: SectionId) {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
      return
    }
    event.preventDefault()
    if (id !== section) window.history.pushState(null, '', sectionPath(id))
    selectSection(id)
  }

  return (
    <nav aria-label="Sections">
      <ul className="rows">
        {SECTIONS.map((item) => {
          const current = item.id === section
          return (
            <li key={item.id}>
              <a
                className={current ? 'row au-row row--selected is-active' : 'row au-row'}
                href={sectionPath(item.id)}
                aria-current={current ? 'page' : undefined}
                onClick={(event) => open(event, item.id)}
              >
                <span className="row__icon" aria-hidden="true">
                  <Icon name={current ? 'CHEVRON_RIGHT' : 'FILE'}/>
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
