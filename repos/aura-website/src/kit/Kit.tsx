import { useState } from 'react'
import { chapters, json, markdown, overview, tokens } from './data'
import { Specimen } from './Specimen'
import './kit.css'

const files = [
  { name: 'Markdown', href: '/docs/aura-ui-kit.md', text: markdown },
  { name: 'JSON', href: '/docs/aura-tokens.json', text: json },
]

export function Kit() {
  const [message, setMessage] = useState('')
  async function copy(file: typeof files[number]) {
    try {
      await navigator.clipboard.writeText(file.text)
      setMessage(`${file.name} copied.`)
    } catch {
      setMessage(`Clipboard unavailable. Download ${file.name} instead.`)
    }
  }
  return (
    <div className="kit" id="top">
      <nav aria-label="UI Kit chapters" id="contents">
        <a href="/">← AURA / DOCS</a>
        <a href="#top">UI Kit · Desktop</a>
        {chapters.map((chapter, index) => (
          <a key={chapter.id} href={`#${chapter.id}`}>
            <span>{String(index + 1).padStart(2, '0')}</span>{chapter.title}
          </a>
        ))}
      </nav>
      <main>
        <header>
          <h1>Aura UI Kit</h1>
          <p>{overview}</p>
          <p>The Markdown handoff includes layout rules, examples and tokens. JSON contains only the tokens.</p>
          <div className="kit-files">
            {files.map(file => (
              <div key={file.name}>
                <button onClick={() => copy(file)}>Copy {file.name}</button>
                <a href={file.href} download>↓ {file.name === 'JSON' ? 'Tokens' : 'Handoff'}</a>
              </div>
            ))}
          </div>
          <div role="status">{message}</div>
        </header>
        {chapters.map((chapter, index) => (
          <section id={chapter.id} key={chapter.id}>
            <div className="kit-meta">
              {String(index + 1).padStart(2, '0')} / {chapter.kind ?? 'Observed'}
              <a href="#contents">Contents ↑</a>
            </div>
            <h2><a href={`#${chapter.id}`}>{chapter.title}</a></h2>
            <p>{chapter.intro}</p>
            {chapter.id === 'colors' && (
              <div className="kit-colors">
                {Object.entries(tokens.colors).map(([role, hex]) => (
                  <div key={role}><i style={{ background: hex }} />{role}<span>{hex}</span></div>
                ))}
              </div>
            )}
            <Specimen id={chapter.id} />
            <dl className="kit-rules">
              {chapter.rows.map(([label, rule]) => (
                <div key={label}><dt>{label}</dt><dd>{rule}</dd></div>
              ))}
            </dl>
            <small>{chapter.source}</small>
          </section>
        ))}
      </main>
    </div>
  )
}
