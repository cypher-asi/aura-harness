/** The repo every real link points into. */
export const REPO_URL = 'https://github.com/cypher-asi/aura-harness'
export const RELEASES_URL = `${REPO_URL}/releases`
export const HARNESS_TREE_URL = `${REPO_URL}/tree/main/repos/aura-harness`
export const HARNESS_BLOB_URL = `${REPO_URL}/blob/main/repos/aura-harness`
export const CONTAINER_IMAGE = 'ghcr.io/cypher-asi/aura-harness'

export interface SiteLink {
  /** Stable key and the row's name. */
  label: string
  /** Where it goes; `null` for a placeholder with no address yet. */
  href: string | null
  /** The short fact on the right of the row. */
  meta: string
}

/**
 * The links panel. Rows with `href: null` are placeholders the repo names
 * no address for; the project README lists them.
 */
export const SITE_LINKS: readonly SiteLink[] = [
  { label: 'GitHub', href: REPO_URL, meta: 'source' },
  { label: 'Releases', href: RELEASES_URL, meta: 'download' },
  { label: 'Docs', href: `${HARNESS_TREE_URL}/docs`, meta: 'repo' },
  { label: 'Changelog', href: `${HARNESS_BLOB_URL}/CHANGELOG.md`, meta: 'repo' },
  { label: 'Issues', href: `${REPO_URL}/issues`, meta: 'github' },
  { label: 'Container', href: `${REPO_URL}/pkgs/container/aura-harness`, meta: 'ghcr' },
  { label: 'X', href: null, meta: 'soon' },
  { label: 'Discord', href: null, meta: 'soon' },
]

/** The docs tab of the left panel: pages of the harness's docs. */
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
]
