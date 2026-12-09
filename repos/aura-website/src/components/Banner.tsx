import { AURA_ART } from '../art'
import { REPO_URL } from '../links'

/**
 * The wide box on top of the page: the name in block letters in the
 * middle, the tagline centred in the room under it, and the one call to
 * action, the GitHub repo, in the top right corner.
 */
export function Banner() {
  return (
    <header className="banner">
      <span className="banner__corner banner__corner--left">
        aura.ai<span className="banner__license"> · MIT · open source</span>
      </span>
      <a className="button banner__cta" href={REPO_URL} target="_blank" rel="noreferrer">
        <span className="banner__cta-long">Get started on </span>GitHub
        <span aria-hidden="true"> ↗</span>
      </a>
      <h1 className="banner__title">
        <span className="visually-hidden">AURA</span>
        <pre className="banner__art" aria-hidden="true">
          {AURA_ART}
        </pre>
      </h1>
      <p className="banner__tagline">
        <span className="banner__prompt">&gt;</span> agentic harness for swarm super intelligence
        <span className="banner__cursor" aria-hidden="true" />
      </p>
    </header>
  )
}
