import { Icon } from '../components/Icon'
import { DesktopRow } from './DesktopRow'

interface FrameProps { exact: boolean }

const controls = ['MENU', 'SUBTRACT', 'MAXIMIZE', 'POWER'] as const
const apps = ['HOME', 'AGENT', 'CODE', 'SETTINGS'] as const

export function Frame({ exact }: FrameProps) {
  return <>
    <figcaption className="sp-caption">{exact ? '1,024 × 720 px · 28 / 46 / 42 columns · 36 panel rows + footer' : 'Hosted desktop · synthetic example at 1×'} · Scroll horizontally to inspect</figcaption>
    <div className="sp-scroll" role="region" aria-label="Scrollable desktop specimen" tabIndex={0}>
      <div className="sp-window">
        <div className="sp-strip">
          <strong>AURA</strong><span className="au-tab is-active">1</span><span className="au-tab sp-busy">2</span>
          <Icon name="GRID"/><Icon name="ADD"/><span className="sp-end"/>
          {controls.map(name => <Icon key={name} name={name}/>)}
        </div>
        <div className="sp-grid">
          <div className="au-pane">
            <div className="au-bar">Agents<span className="sp-end"/><Icon name="SEARCH"/><Icon name="ADD"/></div>
            <DesktopRow icon="CHEVRON_DOWN" text="workspace"/>
            <DesktopRow icon="AGENT" text="Atlas" active/>
            <DesktopRow icon="IN_PROGRESS" text="Scout" meta="Running"/>
            <DesktopRow icon="PENDING" text="Iris" meta="Idle"/>
          </div>
          <div className="sp-chatcol">
            <div className="au-pane">
              <div className="au-bar">Atlas<span className="sp-end"/><Icon name="BRANCH"/><Icon name="ARCHIVE"/></div>
              <div className="sp-pad">
                <div className="sp-bubble">Which files changed in the last turn?</div>
                <div className="sp-label">Atlas</div>
                <div className="sp-prose">I updated <code>layout.ts</code> to reserve a column on each side of the window and added a regression test in <code>layout.test.ts</code>.</div>
                <div className="sp-heading"><Icon name="CHECKMARK"/> Tests passed <span className="sp-end">2 / 2</span></div>
                <div className="sp-bubble">How much room does that leave for chat?</div>
                <div className="sp-label">Atlas</div>
                <div className="sp-prose">At this width, chat gets 46 columns. Closing the right panel gives it another 43 columns, including the gutter.</div>
              </div>
            </div>
            <div className="sp-prompt"><Icon name="ADD"/>Add a follow-up<span className="sp-end"/><Icon name="SEND"/></div>
          </div>
          <div className="sp-stack">
            <div className="au-pane">
              <div className="au-bar">Records<span className="sp-end"/><Icon name="SEARCH"/></div>
              <DesktopRow icon="CHECKMARK_OUTLINE" text="Turn complete" meta="12:04"/>
              <DesktopRow icon="CODE" text="Run tests" meta="12:03"/>
              <DesktopRow icon="EDIT" text="Edit layout.test.ts" meta="12:02"/>
              <DesktopRow icon="EDIT" text="Edit layout.ts" meta="12:01"/>
            </div>
            <div className="au-pane">
              <div className="au-bar"><span className="au-tab is-active">Files</span><span className="au-tab">Tasks</span><span className="au-tab">Plan</span></div>
              <DesktopRow icon="FOLDER_OPEN" text="src"/>
              <DesktopRow icon="FILE" text="layout.ts" meta="+4"/>
              <DesktopRow icon="FILE" text="layout.test.ts" meta="+12"/>
            </div>
          </div>
          <div className="sp-dock" role="img" aria-label="App dock, Home active">{apps.map(name => <Icon key={name} name={name}/>)}</div>
          <div className="sp-footer">Local · auto<span className="sp-end">Ready</span><span className="sp-context"/></div>
        </div>
      </div>
    </div>
  </>
}
