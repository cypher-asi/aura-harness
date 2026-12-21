import { State } from './State'
import { Sample } from './Sample'
import type { CSSProperties } from 'react'
import { Frame } from './Frame'
import { themeTokens } from './theme'
import './specimens.css'

const { colors, typography } = themeTokens
const style = {
  ...Object.fromEntries(Object.entries(colors).map(([role, value]) => [`--sp-${role}`, value])),
  '--sp-mono': `"${typography.mono}", monospace`, '--sp-sans': `${typography.sans}, sans-serif`,
  '--sp-base': `${typography.defaultPx}px`, '--sp-prose': `${typography.proseScale}em`,
} as CSSProperties

function specimen(id: string) {
  switch (id) {
    case 'frame': case 'example': return <Frame exact={id === 'example'} />
    case 'controls': return <Sample title="Copy control · same target across states">
      {['Rest', 'Hover', 'Focus', 'Copied', 'Disabled'].map((label, i) => <State key={label} label={label}><span className={`sp-icon sp-icon-${label.toLowerCase()}`}><svg aria-hidden="true" width="16" height="16" viewBox="0 0 32 32" fill="none" stroke="currentColor" strokeWidth="2">{i === 3 ? <path d="m5 16 7 7 15-16"/> : <><rect x="11" y="10" width="16" height="19" rx="1"/><path d="M21 7V3H5v20h3"/></>}</svg></span></State>)}
    </Sample>
    case 'typography': return <Sample title="Type scale · 14 px base"><State label="Geist Mono / 18 px row">0123456789　Aa Bb Cc</State><State label="Inter / 1.1×"><span className="sp-prose">The plan is ready for review.</span></State><State label="Inline code"><span className="sp-prose">Read <code>layout.ts</code> first.</span></State></Sample>
    case 'chat': return <Sample title="Transcript · message and selection"><div className="sp-wide"><div className="sp-bubble">Where is the grid defined?</div><div className="sp-label">ATLAS</div><div className="sp-prose">See <u>layout.ts</u> for the <mark>column spans</mark> and row heights.</div></div></Sample>
    case 'tasks': return <Sample title="Task drawer · expanded plan"><div className="sp-wide"><div className="sp-heading">⌄　Desktop parity <span className="sp-end">1 / 3</span></div>{[['✓','Measure grid','Done'],['●','Draw panels','Active'],['○','Verify spans','Pending']].map(([glyph,name,status]) => <div key={name} className={'sp-listrow' + (status === 'Active' ? ' sp-selected' : '')}><span className={status !== 'Pending' ? 'sp-accent' : ''}>{glyph}</span>　{name}<span className="sp-end">{status}</span></div>)}</div></Sample>
    case 'overlays': return <Sample title="Context menu · open branch"><div className="sp-menu"><div className="sp-listrow">Open plan</div><div className="sp-listrow sp-selected">Jump to <span className="sp-end">›</span></div><div className="sp-listrow sp-disabled">Copy link</div></div><div className="sp-menu sp-branch"><div className="sp-listrow sp-selected">Implementing task</div><div className="sp-listrow">Agent chat</div></div></Sample>
    case 'composer': return <Sample title="Composer · prompt states"><State label="First turn"><div className="sp-prompt">＋　Ask anything</div></State><State label="Follow-up"><div className="sp-prompt">＋　Add a follow-up</div></State><State label="With attachment"><div className="sp-prompt">＋　Review <code>[file 1]</code></div></State></Sample>
    case 'errors': return <Sample title="Transcript notices · feedback at the source"><div className="sp-wide"><div className="sp-notice"><span className="sp-error">Error</span><span>Message not sent. Your draft is saved; try again.</span></div><div className="sp-notice"><span>Notice</span><span>No implementing task is loaded in this workspace.</span></div></div></Sample>
    default: return null
  }
}

interface SpecimenProps { id: string }

export function Specimen({ id }: SpecimenProps) {
  const content = specimen(id)
  return content && <figure className="aura-specimen" style={style}>{content}</figure>
}
