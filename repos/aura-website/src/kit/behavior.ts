import type { Chapter, Tokens } from './types'

// Source references use Rust crate names; grid rows and columns scale with the font.
export const behaviorChapters: Chapter[] = [
  {
    id: 'navigation', title: 'Desktop navigation',
    intro: 'The numbered title-bar tabs select desktops. The side-column toggle changes the layout of the current desktop, not the active tab.',
    rows: [
      ['Order', 'AURA, numbered desktops, overview grid, add, flexible title space, menu, minimize, maximize or restore, power. Use a 3 px gap at 1×. At 14 px, use 12 px tab labels and the greater of 28 px or (label columns + 2) × 7.2 px for tab width.'],
      ['Front tab', 'Use the same boxes for paint and hit testing. Fill the front tab with selection color and underline it in accent; a busy tab keeps its own accent dot at the top right, even in the background.'],
      ['Hover', 'Fill only the box under the pointer. Keep numbered tabs square and round icon buttons to 3 px. Size the busy dot to one sixth of box height, rounded, but never below two stroke widths.'],
      ['Overview', 'Place the overview button between the numbers and +. Keep it selected while open. Left/Up and Right/Down step through desktops; Home/End select the first/last. Enter or Escape closes the overview.'],
      ['Window actions', 'Use + for a new desktop and the hamburger for the right column. Group minimize, maximize and power at the right; power offers Shut down, Restart and Force quit rather than acting as a close button.'],
    ],
    source: 'aura-desktop/src/tab_bar.rs, tab_bar/style.rs, shell/overview/input.rs',
  },
  {
    id: 'chat', title: 'Transcript interactions',
    intro: 'Hit-test the laid-out transcript, not the terminal cells behind it. Keep selection anchored to document text as blocks move.',
    rows: [
      ['Hover targets', 'Underline the specific link under the pointer and show a hand. Use a text cursor for selectable prose. Highlight a plan card over either its chevron or body; highlight an image attachment by its index within the block.'],
      ['Selection', 'Press and drag to extend from the anchor; double-click selects a word and triple-click the whole text. Holding a drag above or below the transcript scrolls one row per tick.'],
      ['Copy', 'Copy selected document text on release, not the wrapped screen rows. Right-click offers Copy again. Starting a transcript, input or grid selection clears the competing selections.'],
      ['After scrolling', 'Recompute the hover target and cursor even if the pointer has not moved: the old link can scroll away and a new control can arrive beneath it.'],
    ],
    source: 'aura-desktop/src/shell/pointer/chat.rs, shell/pointer/chat_select.rs',
  },
  {
    id: 'composer', title: 'Prompt and attachments',
    intro: 'The shared editor owns the draft, wrapping and caret. Desktop paints those rows in prose type, except for the terminal prompt, which stays monospace.',
    rows: [
      ['Empty draft', 'Show “Ask anything” before the first message and “Add a follow-up” thereafter. Start the hint at the typed-text column; reserve the + at the left for attaching files.'],
      ['Growth and history', 'Grow to eight text rows, then scroll to keep the caret visible. Wheel scrolling overrides caret tracking until the draft or caret changes. Up/Down traverse multiline input before recalling history at the edges; recalling a slash command does not reopen its menu.'],
      ['Attached files', 'Shade [image N], [file N] and @path spans in the text. Draw image thumbnails natively but leave strip captions, remove buttons, + and Stop on the shared grid so their original hit boxes still work.'],
      ['Composition focus', 'Draw IME preedit at the active caret without adding it to the draft. Position the candidate window beneath the painted caret, including in a dialog field; deliver text to the editor only on commit.'],
      ['Submit', 'Enter submits nonblank input. During processing, Enter on a blank prompt with queued work cancels the running turn and sends the oldest queued message now. Do not create a blank message.'],
    ],
    source: 'aura-desktop/src/chat/input.rs, shell/ime.rs; aura-ui-terminal/src/renderer/input/mod.rs, app/keys/chat.rs',
  },
  {
    id: 'tasks', title: 'Task rows and destinations',
    intro: 'A highlighted TASKS row can represent a day, plan, todo, round, task or request item. Resolve its action from that identity rather than its visible index.',
    rows: [
      ['Fold versus open', 'Hit-test the fold glyph separately from the row body. The glyph toggles descendants; the body opens the row’s destination. No Plan has no file to open, so activating that header folds it.'],
      ['Plan work', 'Open the plan file from its header. A todo opens the agent doing it, otherwise the plan at that todo. Open a round through its first request; a task without an agent opens no chat.'],
      ['Request item', 'Prefer the agent the item was given to, then the linked task’s agent. Never substitute the parent request’s agent. For an open-channel member, select the member and show its chat in that channel.'],
      ['Context menu', 'Right-click highlights the target row. Resolve Open plan against that row’s plan; offer a jump to the implementing task on a todo or item. Look up the target again when the action runs rather than reusing the old row number.'],
    ],
    source: 'aura-ui-terminal/src/app/tasks/actions.rs, selection.rs, grouping.rs',
  },
  {
    id: 'overlays', title: 'Menus and image viewer',
    intro: 'An overlay owns its hit region. Closing a menu with an outside press must not also activate the control underneath.',
    rows: [
      ['Card layers', 'Paint the menu over the panel with a 1 px border and 3 px corners. Center each label on a taller-than-cell row. Fill the highlighted band edge to edge inside the border. Test the last painted card first; map painted row bounds back to logical items. Frame and blank padding consume clicks without running an item.'],
      ['Menu pointer', 'Use the shared 24-column menu minimum. Hover selects the row and opens its submenu, or closes the previous branch. Test the submenu first where cards overlap. Consume the press that dismisses the menu.'],
      ['Menu focus', 'Up/Down and Home/End move the highlight, skipping disabled main-menu items. Right or Enter opens a highlighted branch; Enter runs a leaf. Left or Escape in a submenu returns to its parent. Escape at the root closes it. An unhandled key closes the menu and continues to its normal recipient.'],
      ['Lightbox bounds', 'Dim the entire window with black at 72% opacity. Fit the image without cropping, stretching or upscaling; reserve a two-row margin and 1.5 rows for the single-line caption.'],
      ['Lightbox input', 'Capture pointer presses and wheel input while open. Pressing the image does nothing; pressing outside it or typing Escape closes it. Route viewer navigation keys to the shared image dialog, not to the transcript.'],
    ],
    source: 'aura-ui/src/design.rs; aura-ui-terminal/src/app/context_menu/{mod,input}.rs; aura-desktop/src/paint/menu_card.rs, viewer/lightbox/mod.rs, shell/pointer/lightbox.rs',
  },
  {
    id: 'scrolling', title: 'Scroll position and following',
    intro: 'Keep one logical row position for wheel input, page keys, history jumps and the scrollbar. Map that position into the native block layout rather than maintaining a second scroll offset.',
    rows: [
      ['Anchor', 'Map the fraction traversed in the anchor block’s grid rows to the same fraction of its pixel height, including its leading gap. Scale the fractional glide the same way so crossing a row does not jump.'],
      ['Edges', 'At the top, show a gap before the first block. Scroll that gap away with the content. Clip at the body border strokes, not the inner cells; do not add a permanent bottom margin. Short conversations sit at the top.'],
      ['Following a turn', 'Keep space below the tail. Bring the newly sent user message up toward the first gap and let the reply fill the space below it without moving the view. Once the reply reaches the reserved space, advance only by the content added.'],
      ['Wheel and touchpad', 'By default a wheel notch targets 16 rows. Notches within 150 ms accelerate by a factor of 1.5 up to 8×. Ease the remaining distance with a 30 ms time constant; apply touchpad pixel movement directly at 6× gain.'],
    ],
    source: 'aura-desktop/src/chat/scroll/mod.rs, shell/glide.rs; aura-ui-terminal/src/app/runway.rs',
  },
  {
    id: 'keyboard', title: 'Key routing and focus',
    intro: 'Handle overview and phone-mode keys before window shortcuts. Forward remaining keys to the front tab as terminal key events, preserving modifiers.',
    rows: [
      ['Desktop focus', 'Ctrl+Tab selects the next desktop; Ctrl+Shift+Tab selects the previous one. Super+number focuses by tab number. Outside macOS, Ctrl or Alt plus the number also works. Read the unmodified digit for this shortcut.'],
      ['Clipboard and tabs', 'Use Super+C/V/T/W or, outside macOS, Ctrl+Shift+C/V/T/W for copy, paste, new tab and close tab. Leave bare Ctrl+C/V/T/W to the app. Copy the active selection first; if none, ask the front tab to copy. Shift+Insert also pastes.'],
      ['Zoom', 'With the window chord, + or = and − change font size one pixel at a time, clamped to 8–40 px; 0 restores 14 px. Recompute cell-based geometry at the new size.'],
      ['Editor versus transcript', 'In the prompt, Ctrl+Up/Down moves the caret to the draft start/end. Ctrl+Home/End moves the transcript to its top/bottom. PageUp/PageDown scroll a chat page rather than moving the insertion point.'],
      ['Modal ownership', 'Escape during list reorder restores the list and consumes the key. Route dialog keys to the active modal instead of letting the prompt submit or recall history behind it. Translate Shift+Tab as BackTab, not as typed whitespace.'],
    ],
    source: 'aura-desktop/src/shell/keys.rs, theme.rs; aura-ui-terminal/src/app/keys/{mod,chat}.rs',
  },
  {
    id: 'motion', title: 'Transitions and feedback',
    intro: 'Use the shared fold motion for panels and viewer presence. Preserve the position already on screen when a transition reverses.',
    rows: [
      ['Timing', 'Use a 150 ms cubic-out fold. Keep jump feedback for two fold durations (300 ms); keep copied feedback for two seconds so it remains readable after the pointer leaves the action.'],
      ['Drawer reversal', 'If the attached strip changes direction mid-slide, start the reverse slide at its drawn position. Move the strip independently of the input slide. At expiry discard the transition before painting the plain frame.'],
      ['Viewer exit', 'Fade the backdrop and picture rather than scaling the picture. Keep the last picture through the closing fade; closing during entry reverses from the current opacity.'],
      ['Busy indicators', 'Between layout ticks update only tagged quads: recolor shimmer spans and restamp spinner or aura glyphs while preserving their clip. Leave static transcript and grid quads alone.'],
    ],
    source: 'aura-ui/src/design.rs; zui/src/kit/aura/sizes.rs; aura-desktop/src/shell/strip_slide.rs, viewer/lightbox/mod.rs, paint/motion.rs',
  },
  {
    id: 'errors', title: 'Failures, delays and notices',
    intro: 'Distinguish a slow result from a known failure. Keep feedback beside the affected content when an action has no destination.',
    rows: [
      ['Slow image', 'On first open, show only the backdrop while waiting. When stepping between images, keep the previous picture and its caption instead. After 300 ms without the requested picture, replace the stand-in with a muted image icon.'],
      ['Unreadable image', 'Show the faint image icon immediately on a known read failure; do not wait for the loading delay. Keep the viewer dismissible in the same way as a successful image.'],
      ['Unavailable task', 'If a jump cannot find its task, warn why: no implementing task, a plan build, a task hidden by scope, or one not loaded. Do not move the highlight to an unrelated visible task.'],
      ['Transcript notice', 'Put the kind label at the left text edge in secondary ink, then leave two cell widths before the muted message. Align wrapped lines with the message rather than the label. Use terminal type for facts and omit the bullet prefix.'],
      ['System attention', 'Collect alerts across tabs. Emit a desktop notification for each only when desktop alerts are enabled; request window attention instead of a terminal bell when the bell setting is enabled.'],
    ],
    source: 'aura-desktop/src/paint/menu_card.rs, viewer/lightbox/mod.rs, chat/notice.rs, shell/alerts.rs; aura-ui-terminal/src/app/tasks/actions.rs',
  },
]

export const behaviorTokens = {
  navigation: { iconRadiusPx: 3, busyDotHeightFraction: '1/6', busyDotMinStrokes: 2 },
  composer: { maxTextRows: 8 },
  overlays: { menuBorderPx: 1, menuRadiusPx: 3, menuMinColumns: 24, backdropAlpha: 0.72, marginRows: 2, captionRows: 1.5 },
  scrolling: { notchRows: 16, spinWindowMs: 150, spinGain: 1.5, maxGain: 8, touchpadGain: 6, easeMs: 30 },
  keyboard: { minFontPx: 8, defaultFontPx: 14, maxFontPx: 40, zoomStepPx: 1 },
  motion: { foldMs: 150, foldEasing: 'cubic-out', jumpFlashMs: 300, copiedFlashMs: 2000 },
  errors: { imageLoadingDelayMs: 300, noticeLabelGapCells: 2 },
} as const satisfies Tokens
