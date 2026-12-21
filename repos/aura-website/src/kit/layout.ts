import type { Chapter, Tokens } from './types'
import { themeTokens } from './theme'

const padPxAt1x = 6
export const layoutTokens = {
  padPxAt1x, stripHeightPxAt1x: padPxAt1x + themeTokens.controls.defaultIconButtonPx,
  edgeInsetCols: 1, gutterCols: 1, agentsShare: 0.24, sideShare: 0.24,
  sideWithoutAgentsShare: 0.35, sideTabsCols: 42, chatReserveCols: 30,
  sideReserveCols: 20, slidingMinCols: 3, recordsShare: 0.5, stackedMinRows: 6,
  chatTextMinRows: 4, chatUnderMaxDrawerRows: 3, footerRows: 1, inputBoxExtraRows: 1,
} as const satisfies Tokens

export const layoutChapters: Chapter[] = [
  {
    id: 'frame', title: 'Desktop anatomy',
    intro: 'Start with a grid below the window tab strip. Use its rectangles for both paint and hit testing. Inside chat, measure rich text in pixels rather than counting characters.',
    rows: [
      ['A · Agents', 'Keep the workspace and agent list on the left. The optional right column must not shift this edge. The list can scroll without moving the conversation.'],
      ['B · Chat', 'Give this column all remaining width. Stack the header, transcript and docked controls vertically. Keep the footer outside the transcript clip.'],
      ['C · Dock', 'Under Agents, place small Carbon icons in unframed 2 × 1 cell targets. Lead with two columns, then leave three between icons (two if tight). Use accent for the foreground app and a fill on hover. Model, status and context belong under chat.'],
      ['D · Inspectors', 'Records above, side tools below. If only one is shown, it takes the whole right column. Closing that column returns its width and gutter to chat.'],
    ],
    source: 'aura-ui-terminal / renderer / mod, columns, column_rows, shell/dock · aura-desktop / chat / layout',
  },
  {
    id: 'resize', title: 'Grid & resizing',
    intro: 'Work in physical pixels after applying display scale once. C is the fitted grid width minus a column at each edge. Hosted windows have no extra terminal title row. Subtraction of available space bottoms out at zero.',
    rows: [
      ['Tab strip', 'At font size f after scaling, cell width w = 0.6f and height h = round(1.3f). Pad p = round(6 × scale). Strip height = p + round(h × 14/9): top padding plus one icon button, with no bottom gap. At 14 px and 1×, h = 18 px and the strip is 6 + 28 = 34 px.'],
      ['Fit', 'For area W × H below the strip, columns = floor((W − 2p)/w). Overhang o = strip height − h. Rows = floor((H − max(2p, o))/h). Keep at least one cell per axis.'],
      ['Origin', 'Below the strip, floor half the leftover width for x and half (leftover height − o) for y. Clamp both to zero. Add column × w and row × h to that origin. Invert and floor for pointer input; clamp a selection drag to the grid.'],
      ['Agents', 'Default floor(0.24C). When dragged, round(C × left share), capped at max(0, C − 52). Reserve 30 for chat, 20 for the side and two single-column gaps even while the right is closed.'],
      ['Side', 'Used = Agents width + 1, or zero without Agents. Room = max(0, C − used − 31). Default = min(max(42, floor(C × share)), max(20, room)); share is 0.24 with Agents, 0.35 without. The 42 fits desktop tabs. A dragged value instead takes min(round(C × right share), room). These are allocation requests, not hard minima on tiny screens.'],
      ['Slide', 'Anchor the side to the right. While opening or closing, round(full width × openness); omit it and its gutter below 3 columns. At full open use the allocated width directly.'],
      ['Stack', 'Split right height R equally, no spacer row. On drag, keep k = min(6, floor(R/2)) rows per panel. Top gets round(R × records share) clamped to [k, R − k].'],
      ['Hit bands', 'Across chat rows, take the gap plus the border on its right, leaving the left panel’s scrollbar alone. Center of band represents the edge. For the horizontal split take the last row above and first below across the side width. Suppress dividers under covering overlays.'],
      ['Drag math', 'Subtract the band-center offset from the pointer column. Store the distance from the relevant outer edge divided by full panel span, not chat width. For records measure from stack top over stack height. Clamp shares to 0…1 and reapply on resize.'],
      ['Short window', 'Protect the chat header, two border rows and four text rows, plus one footer row and the first input row with one box row. Shrink drawer first, then extra input, whole reply card, plan/review, benchmarks and finally queue. A maximized drawer allows just three total chat rows.'],
    ],
    source: 'aura-desktop/src/tab_bar.rs; aura-ui/src/design.rs; aura-desktop / grid, chrome / layout & drag · aura-ui-terminal / renderer / columns, column_rows',
  },
  {
    id: 'example', title: 'Worked layout', kind: 'Example',
    intro: 'Build the frame above for a 1,024 × 720 px client at 1× with 14 px text. Assume 36 available panel rows after reserving the footer, both side panels visible and no stored splits. Coordinates exclude the end edge.',
    rows: [
      ['01 · Measure', 'w = 8.4 px, h = 18 px. Fit 120 × 37 cells at (8, 36) after the 34 px strip. Inset one column at either edge: C = 118. Keep fractional advances until drawing.'],
      ['02 · Allocate', 'Agents 28, used 29, side room 58. Side takes 42 rather than 28. Chat gets 118 − 28 − 42 − 2 = 46. Relative spans: [0,28), [29,75), [76,118).'],
      ['03 · Draw', 'Agents x 16.4…251.6, chat 260…646.4, inspectors 654.8…1007.6 px. Stack two 324 px panels without a gap. Input starts at y 648; footer at 684. The remaining 18 px below the footer are outside the grid.'],
      ['04 · Exercise', 'Drag right share to 0.25: 30 columns right, 58 chat. Close it: 89 chat, still 28 left. Drag records to 0.9 after reopening: clamp to 30 rows above and 6 below.'],
    ],
    source: 'Derived fixture · dimensions before stroke rasterization',
  },
]

export const portChapters: Chapter[] = [
  {
    id: 'access', title: 'Accessible ports', kind: 'Adaptation',
    intro: 'These are recommendations for other platforms, not claims about the native accessibility tree or breakpoints.',
    rows: [
      ['Reading order', 'Name the window tabs, navigation, transcript, input and inspectors. Give icon actions explicit names. Expose selected, expanded, busy and disabled states separately from color. Pair status dots with text.'],
      ['Keyboard', 'Use one tab stop per composite, arrows within tabs, and a visible high-contrast focus outline. Give splitters orientation, bounds, current size, arrow adjustment and reset. Trap focus only for modal dialogs; restore it to the opener.'],
      ['Streaming', 'Announce complete turns and status changes politely, not every token. Announce blocking failures once with a recovery action. Preserve drafts, selection and reading position across retries and reflow.'],
      ['Vision & motion', 'Check normal text against its actual fill at 4.5:1 and essential boundaries at 3:1. Offer stronger semantic overrides for low-contrast muted text. Honor reduced motion by snapping slides and replacing pulses with a stable label.'],
      ['Narrow & touch', 'Before squeezing chat below its reserve, move inspectors then Agents to dismissible sheets. Restore the last splits on return. Keep text zoom independent of panel visibility. Expand touch targets toward 44 logical px without overlapping neighboring actions.'],
    ], source: 'Porting guidance',
  },
  {
    id: 'parity', title: 'Parity checklist', kind: 'Verification',
    intro: 'Run the same fixture in each renderer. Compare geometry first, then state changes. Record font, scale, theme and window size alongside every capture.',
    rows: [
      ['Geometry', 'At 1× match all three spans in the worked layout. Repeat at 2× and a fractional scale. Check long tab names, scrollbar clearance and both extreme splitter positions.'],
      ['Appearance', 'Compare regular type, code, icons, border joins, hover, selection and focus side by side. Switch theme with an overlay open: no stale glyph or background colors.'],
      ['Conversation', 'Stream a long reply containing a link, list and code. Scroll up, select and copy across lines, then return to the tail. Verify appends do not steal a detached viewport.'],
      ['Composer', 'Grow a multiline draft, open tasks, shorten the window and maximize the drawer. Confirm shrink order and restoration. Check pending, active, completed and failed work.'],
      ['Recovery', 'Open nested controls by keyboard, cancel one layer at a time and verify no underlying action fired. Induce a send failure, read the reason and verify recovery does not duplicate a turn.'],
      ['Port checks', 'Repeat without a pointer, at 200% text zoom, with reduced motion and a screen reader. Check the active destination is named and no essential action is clipped.'],
    ], source: 'Acceptance scenarios · last row targets adaptations',
  },
]
