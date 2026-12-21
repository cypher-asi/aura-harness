import { Heading } from './Heading'
import { layoutTokens } from './layout'

interface FrameProps { exact: boolean }

export function Frame({ exact }: FrameProps) {
  return <>
    <figcaption className="sp-caption">{exact ? 'Worked layout · 1,024 px at 1×' : 'Desktop anatomy · annotated frame'}</figcaption>
    <div className="sp-scroll" role="region" aria-label="Scrollable desktop specimen" tabIndex={0}>
      <div className={exact ? 'sp-window sp-exact' : 'sp-window'}>
        {exact && <div className="sp-ruler"><span>28 cols · [0,28)</span><span>48 cols · [29,77)</span><span>42 cols · [78,120)</span></div>}
        <div className="sp-strip" style={{ height: layoutTokens.stripHeightPxAt1x, paddingTop: layoutTokens.padPxAt1x }}><span className="sp-tab">1</span><span>2</span><span>▦</span><span>＋</span><span className="sp-end">☰　 ─　 □　 ⏻</span></div>
        <div className="sp-grid">
          <div className="sp-pane"><Heading letter="A" title="Agents"/><div className="sp-pad sp-label">WORKSPACE</div><div className="sp-listrow">⌄　aura</div><div className="sp-listrow sp-selected"><span className="sp-accent">●</span>　Atlas</div><div className="sp-listrow">○　Scout</div></div>
          <div className="sp-chatcol"><div className="sp-pane"><Heading letter="B" title="Chat / Atlas"/><div className="sp-pad"><div className="sp-bubble">Check the desktop layout.</div><div className="sp-label">ATLAS</div><div className="sp-prose">The grid is ready. Both inspectors share the right column.</div></div></div>
            <div className="sp-pane"><Heading letter="C" title="Dock"/><div className="sp-listrow">⌄　Tasks <span className="sp-end">1 / 2</span></div><div className="sp-prompt">＋　Add a follow-up</div></div></div>
          <div className="sp-stack"><div className="sp-pane"><Heading letter="D" title="Inspectors"/><div className="sp-pad sp-label">RECORDS</div><div className="sp-listrow">Turn complete</div><div className="sp-listrow">Layout checked</div></div><div className="sp-pane"><div className="sp-heading"><span className="sp-tab">Files</span> Tasks　Plan</div><div className="sp-listrow">⌄　src</div><div className="sp-listrow">　　layout.ts</div></div></div>
        </div><div className="sp-footer"><span className="sp-accent">●</span> Ready <span className="sp-end">{exact ? '120 columns · 20 panel rows · 1 footer row' : 'Desktop 1'}</span></div>
      </div>
    </div>
  </>
}
