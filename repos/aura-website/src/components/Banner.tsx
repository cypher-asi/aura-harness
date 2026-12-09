import { AURA_ART } from '../art'

/** The wide box on top of the page with the ASCII-art name. */
export function Banner() {
  return (
    <header className="banner">
      <span className="banner__corner banner__corner--left">aura.ai</span>
      <span className="banner__corner banner__corner--right">MIT · open source</span>
      <div className="banner__center">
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
      </div>
    </header>
  )
}
