import { useEffect } from 'react'
import { Banner } from './components/Banner'
import { LinksPanel } from './components/LinksPanel'
import { MenuPanel } from './components/MenuPanel'
import { SectionPanel } from './components/SectionPanel'
import { sectionFromHash, useSiteStore } from './store'

/** The page: the banner on top, then the menu, the section and the links. */
export function App() {
  const selectSection = useSiteStore((state) => state.selectSection)

  // The URL hash names the section, so links, reloads and back work.
  useEffect(() => {
    const onHashChange = () => selectSection(sectionFromHash(window.location.hash))
    window.addEventListener('hashchange', onHashChange)
    return () => window.removeEventListener('hashchange', onHashChange)
  }, [selectSection])

  return (
    <div className="page">
      <Banner />
      <main className="columns">
        <MenuPanel />
        <SectionPanel />
        <LinksPanel />
      </main>
    </div>
  )
}
