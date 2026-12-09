import type { SiteLink } from '../links'

interface LinkListProps {
  links: readonly SiteLink[]
}

/** Rows of outside links: the name on the left, a fact on the right. */
export function LinkList({ links }: LinkListProps) {
  return (
    <ul className="rows">
      {links.map((link) => (
        <li key={link.label}>
          {link.href ? (
            <a className="row" href={link.href} target="_blank" rel="noreferrer">
              <span className="row__icon" aria-hidden="true">
                ↗
              </span>
              <span className="row__name">{link.label}</span>
              <span className="row__meta">{link.meta}</span>
            </a>
          ) : (
            <span className="row row--placeholder" aria-disabled="true">
              <span className="row__icon" aria-hidden="true">
                ·
              </span>
              <span className="row__name">{link.label}</span>
              <span className="row__meta">{link.meta}</span>
            </span>
          )}
        </li>
      ))}
    </ul>
  )
}
