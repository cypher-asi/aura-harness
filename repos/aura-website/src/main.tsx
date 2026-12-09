import { StrictMode } from 'react'
import { createRoot, hydrateRoot } from 'react-dom/client'
import { App } from './App'
import './styles/tokens.css'
import './styles/fonts.css'
import './styles/app.css'
import './styles/panels.css'
import './styles/prose.css'

const root = document.getElementById('root')
if (!root) {
  throw new Error('index.html has no #root element')
}

const app = (
  <StrictMode>
    <App />
  </StrictMode>
)

// The built pages come prerendered (scripts/prerender.mjs): take over
// their markup. The dev server's page is empty: render it.
if (root.hasChildNodes()) {
  hydrateRoot(root, app)
} else {
  createRoot(root).render(app)
}
