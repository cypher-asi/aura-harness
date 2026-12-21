import { Icon } from './Icon'
import type { SiteLink } from '../links'

interface LinkListProps {
  links: readonly SiteLink[]
}

/** Rows of links: the name on the left, a fact on the right. */
export function LinkList({ links }: LinkListProps) {
  return (
    <ul className="rows">
      {links.map((link) => (
        <li key={link.label}>
          <a
            className="row au-row"
            href={link.href}
            target={link.internal ? undefined : '_blank'}
            rel={link.internal ? undefined : 'noreferrer'}
          >
            <span className="row__icon" aria-hidden="true">
              <Icon name={link.internal ? 'GRID' : 'ARROW_UP_RIGHT'}/>
            </span>
            <span className="row__name">{link.label}</span>
            <span className="row__meta">{link.meta}</span>
          </a>
        </li>
      ))}
    </ul>
  )
}
