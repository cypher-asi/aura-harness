import type { Chapter, Tokens } from './types'

export const themeTokens = {
  // Default night (cyber) values. Keep roles distinct even where their values match.
  colors: {
    background: '#191919', foreground: '#ffffff', text: '#f2f2f2',
    primary: '#ffffff', secondary: '#808080', muted: '#808080', faint: '#5a5a5a',
    accent: '#01f4cb', success: '#01f4cb', warning: '#01f4cb', error: '#e06c75', pending: '#ffffff',
    surface: '#242424', surfaceHover: '#2e2e2e', selection: '#383838',
    onSelection: '#ffffff', onTextSelection: '#000000',
    listPrimary: '#b3b3b3', listSecondary: '#808080', syntaxKeyword: '#cb01f4',
  },
  typography: {
    mono: 'Geist Mono', sans: 'Inter', defaultPx: 14, minPx: 8, maxPx: 40,
    cellWidthEm: 0.6, rowHeightEm: 1.3, proseScale: 1.1,
  },
  spacing: {
    rowInsetCols: 1, iconCols: 2, iconGapCols: 1, nameStartCol: 4,
    listGapRows: 0.5, headingRows: 1, messageGapRows: 1, buttonGapCols: 1,
  },
  controls: {
    smallPadCols: 1, largePadCols: 2, squarePadCols: 0,
    stripGapPxAt1x: 3, labelPxAt1x: 12, defaultIconPx: 16, defaultIconButtonPx: 28, iconButtonRadiusPx: 3,
  },
  motion: { foldMs: 150, foldEasing: 'cubic-out', copiedMs: 2000, jumpFlashMs: 300 },
} as const satisfies Tokens

export const themeChapters: Chapter[] = [
  {
    id: 'colors', title: 'Semantic color',
    intro: 'Resolve colors by role from the active palette. These hex values describe night mode, not fixed colors for every appearance.',
    rows: [
      ['Reading order', 'Use text for replies and primary for the user’s words. In a list, use listPrimary for the name and listSecondary for the description. Reserve faint for lines and guides, not sentences.'],
      ['Surfaces', 'Start with background. Give list cells, user messages and code boxes the surface fill. A hovered cell takes surfaceHover; a selected row takes selection with onSelection ink.'],
      ['Text selection', 'Highlight a text range with accent and draw its letters in onTextSelection. Do not use the selected-row pair: a range and a current item communicate different things.'],
      ['Status', 'Ready and waiting share the green accent; distinguish them by glyph. Pending has its own neutral role. Use red for failure and purple for syntax keywords, not as additional status colors.'],
      ['Appearance changes', 'Start with the saved appearance (night on first launch). A named palette can override it for the run. Changing modes releases that override; changing panel borders does not.'],
    ],
    source: 'aura-ui-widgets/src/themes/{cyber,choice}.rs; aura-ui/src/appearance/mod.rs',
  },
  {
    id: 'typography', title: 'Type and grid',
    intro: 'Use Geist Mono to establish the grid. Inter adds a proportional reading face without changing the alignment of adjacent controls.',
    rows: [
      ['Cell metrics', 'At 14 px a cell is 8.4 px wide and a row is 18 px high. Multiply the font size by 0.6 for advance; round 1.3 times the size to a whole pixel for row height so rules meet cleanly. Clamp the base size to 8–40 px.'],
      ['Conversation', 'Set message prose in regular Inter at 1.1 times the base size. Keep code, file contents, tool output and thinking in mono. Draw inline code on surface with secondary ink; a plain path or identifier needs no box.'],
      ['Inline code', 'At the default size, leave 2 px on each side and 4 px above the capitals and below the baseline. Scale those insets with the base size and leave a visible gap between consecutive code boxes.'],
      ['Labels and facts', 'Set a list heading in capitals on the content face at item size, in the secondary list color. Keep counts, times and IDs in secondary mono; align a header’s trailing fact to the end. Use contrast rather than bold to separate list tiers.'],
      ['Alignment', 'Inset a row by one cell, reserve two for the icon and leave one blank before the name. Start names at column offset four even when there is no icon. A heading occupies one row; leave one row between messages.'],
      ['List rhythm', 'Add half a grid row, rounded to whole pixels, per item rather than per line. At the default size a single-line item takes 27 px and a two-line item takes 45 px.'],
    ],
    source: 'aura-desktop/src/theme.rs; aura-ui/src/design.rs; aura-ui-widgets/src/design.rs',
  },
  {
    id: 'controls', title: 'Icons, controls and states',
    intro: 'Size controls from the cell metrics. Keep the target stable while its ink, fill or outline changes state.',
    rows: [
      ['Icon geometry', 'Use the IBM Carbon outlines on their 32-unit grid. Fit a small icon inside two columns by one row, using an even pixel side and a whole-pixel origin. Rotate the fold chevron a quarter turn rather than swapping unrelated glyphs.'],
      ['Icon buttons', 'Center a large icon in a borderless square whose side is round(cell height × 14/9), independent of list pitch. At the default size this is a 16 px icon in a 28 px target with 6 px clear on each side. Round the hover fill by 3 px.'],
      ['Text buttons', 'Leave one column on each side of small button text and two for large; square buttons have no side padding. Separate adjacent buttons by one column. At rest use muted ink without fill; on hover use listPrimary ink on surfaceHover.'],
      ['Panel borders', 'Default to rounded panel frames. Resolve the left, main, kernel and side border flags independently; all four start on. Panel frame visibility and tab style are separate settings.'],
      ['Panel tabs', 'Full tabs have a faint outline; the other styles retain just the bottom stroke or no line. Mark the shown tab’s line with accent and brighten its label. Without a line, use accent on the label itself. Shade an unselected tab under the pointer.'],
      ['Feedback', 'Use accent ink for an active panel icon. After a copy, show the success check for two seconds before restoring the action. Fold the list and turn its chevron together over 150 ms with cubic ease-out; a jump highlight holds for one fold interval and fades over the next.'],
    ],
    source: 'aura-desktop/src/{chrome/style,shapes/icon}.rs; aura-ui/src/{design,appearance/borders}.rs; aura-ui-widgets/src/design.rs; zui/src/kit/aura/sizes.rs',
  },
]
