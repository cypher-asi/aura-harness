import { behaviorChapters, behaviorTokens } from './behavior'
import { layoutChapters, layoutTokens, portChapters } from './layout'
import { themeChapters, themeTokens } from './theme'

export const chapters = [...layoutChapters, ...themeChapters, ...behaviorChapters, ...portChapters]
export const tokens = {
  version: 1, revision: '48b1967c7e8c', palette: 'night',
  ...themeTokens, layout: layoutTokens, behavior: behaviorTokens,
}
export const json = JSON.stringify(tokens, null, 2) + '\n'
export const overview = 'Rebuild Aura’s desktop interface in any toolkit. Start with the measured frame, then apply the night palette and interaction rules. Observed rules describe desktop source ' + tokens.revision + '; examples and porting recommendations are labeled separately.'
export const markdown = [
  '# Aura UI Kit · Desktop', overview,
  'Units: Px at 1× unless scaled, Cols and Rows in grid cells, Ms in milliseconds, Em relative to font size, Share as a fraction. Colors are sRGB hex.',
  '```text\n  28 cols         48 cols                  42 cols\n+-----------+ +-----------------------+ +----------------+\n| A Agents  | | B Chat                | | D Records      |\n|           | |                       | +----------------+\n|           | +-----------------------+ |   Side tools   |\n|           | | C Dock                | |                |\n+-----------+ +-----------------------+ +----------------+\n```',
  ...chapters.flatMap(c => [
    `## ${c.title}`, `${c.kind ?? 'Observed'} · ${c.source}`, c.intro,
    c.rows.map(([name, rule]) => `- ${c.kind === 'Verification' ? '[ ] ' : ''}**${name}:** ${rule}`).join('\n'),
  ]),
  '## Tokens', '```json\n' + json + '```', '',
].join('\n\n')
