/** The site's own address: canonical URLs and the preview image hang off it. */
export const SITE_URL = 'https://aura.ai'

/** The repo every real link points into. */
export const REPO_URL = 'https://github.com/cypher-asi/aura-harness'
export const RELEASES_URL = `${REPO_URL}/releases`
export const HARNESS_TREE_URL = `${REPO_URL}/tree/main/repos/aura-harness`
export const HARNESS_BLOB_URL = `${REPO_URL}/blob/main/repos/aura-harness`
export const X_HANDLE = '@aura_asi'
export const X_URL = 'https://x.com/aura_asi'

/** The company behind Aura, credited at the foot of the links panel. */
export const CYPHER_URL = 'https://cypher.net'

export interface SiteLink {
  /** Stable key and the row's name. */
  label: string
  /** Where it goes. */
  href: string
  /** The short fact on the right of the row. */
  meta: string
  internal?: boolean
}

/** The links panel: where Aura lives outside this site. */
export const SITE_LINKS: readonly SiteLink[] = [
  { label: 'GitHub', href: REPO_URL, meta: 'source' },
  { label: 'Releases', href: RELEASES_URL, meta: 'download' },
  { label: 'Docs', href: `${HARNESS_TREE_URL}/docs`, meta: 'repo' },
  { label: 'Changelog', href: `${HARNESS_BLOB_URL}/CHANGELOG.md`, meta: 'repo' },
  { label: 'Issues', href: `${REPO_URL}/issues`, meta: 'github' },
  { label: 'X', href: X_URL, meta: X_HANDLE },
]

export const KIT_PATH = '/docs/ui-kit'

/** Documentation links in the left panel. */
export const DOC_LINKS: readonly SiteLink[] = [
  { label: 'README', href: `${HARNESS_BLOB_URL}/README.md`, meta: 'start' },
  { label: 'Running', href: `${HARNESS_BLOB_URL}/docs/running.md`, meta: 'setup' },
  { label: 'CLI', href: `${HARNESS_BLOB_URL}/docs/cli.md`, meta: 'usage' },
  { label: 'Architecture', href: `${HARNESS_BLOB_URL}/docs/architecture.md`, meta: 'layers' },
  { label: 'Agents', href: `${HARNESS_BLOB_URL}/docs/agents.md`, meta: 'swarm' },
  {
    label: 'Software factory',
    href: `${REPO_URL}/blob/main/docs/software-factory.md`,
    meta: 'flow',
  },
  { label: 'API', href: `${HARNESS_BLOB_URL}/docs/api.md`, meta: 'wire' },
  { label: 'UI Kit', href: KIT_PATH, meta: 'design', internal: true },
]
