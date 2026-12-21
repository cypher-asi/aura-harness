import { StrictMode } from 'react'
import { createRoot, hydrateRoot } from 'react-dom/client'
import { App } from './App'
import { Kit } from './kit/Kit'
import { KIT_PATH } from './links'
import './styles/tokens.css'
import './styles/fonts.css'
import './styles/app.css'
import './styles/panels.css'
import './styles/prose.css'
import './styles/chrome.css'

const root = document.getElementById('root')
if (!root) {
  throw new Error('index.html has no #root element')
}

const pathname = window.location.pathname.replace(/\/$/, '')
const Page = pathname === KIT_PATH || pathname === `${KIT_PATH}.html` ? Kit : App
const app = (
  <StrictMode>
    <Page />
  </StrictMode>
)

// The built pages come prerendered (scripts/prerender.mjs): take over
// their markup. The dev server's page is empty: render it.
if (root.hasChildNodes()) {
  hydrateRoot(root, app)
} else {
  createRoot(root).render(app)
}
