import type { ReactNode } from 'react'

interface PanelProps {
  /** The panel bar: a title or tabs. */
  bar: ReactNode
  /** The bar's far-right fact, as the app's panel bars carry one. */
  fact?: string
  /** Names the panel for assistive tech. */
  label: string
  className?: string
  children: ReactNode
}

/** A bordered panel with a bar on top, like the Aura app's panels. */
export function Panel({ bar, fact, label, className, children }: PanelProps) {
  return (
    <section className={className ? `panel ${className}` : 'panel'} aria-label={label}>
      <header className="panel__bar">
        <div className="panel__bar-main">{bar}</div>
        {fact ? <span className="panel__fact">{fact}</span> : null}
      </header>
      <div className="panel__body">{children}</div>
    </section>
  )
}
