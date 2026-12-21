import { paths } from './carbon'

export type IconName = keyof typeof paths
interface IconProps { name: IconName }

/** Decorative: the enclosing action supplies the accessible name. */
export function Icon({ name }: IconProps) {
  return <svg aria-hidden="true" className="au-icon" viewBox="0 0 32 32" fill="currentColor">
    {paths[name].map(d => <path key={d} d={d} />)}
  </svg>
}
