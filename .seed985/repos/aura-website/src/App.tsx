import { useEffect } from 'react'
import { Banner } from './components/Banner'
import { LinksPanel } from './components/LinksPanel'
import { MenuPanel } from './components/MenuPanel'
import { SectionPanel } from './components/SectionPanel'
import { sectionInfo, sectionPath } from './sections'
import { sectionFromHash, sectionFromPath, useSite } from './store'

/** The page: the banner on top, then the menu, the section and the links. */
export function App() {
  const section = useSite((state) => state.section)
  const selectSection = useSite((state) => state.selectSection)

  // The path names the section, so links, reloads and back work. An old
  // hash link (`/#faq`) is moved to its path.
  useEffect(() => {
    const fromHash = sectionFromHash(window.location.hash)
    if (fromHash) {
      window.history.replaceState(null, '', sectionPath(fromHash))
      selectSection(fromHash)
    }
    const onPopState = () => selectSection(sectionFromPath(window.location.pathname))
    window.addEventListener('popstate', onPopState)
    return () => window.removeEventListener('popstate', onPopState)
  }, [selectSection])

  useEffect(() => {
    document.title = sectionInfo(section).title
  }, [section])

  return (
    <div className="page">
      <div className="frame">
        <Banner />
        <main className="columns">
          <MenuPanel />
          <SectionPanel />
          <LinksPanel />
        </main>
      </div>
    </div>
  )
}
