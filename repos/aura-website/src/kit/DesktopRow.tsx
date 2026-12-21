import { Icon, type IconName } from '../components/Icon'

interface DesktopRowProps { icon: IconName; text: string; meta?: string; active?: boolean }

export function DesktopRow({ icon, text, meta, active }: DesktopRowProps) {
  return <div className={active ? 'au-row is-active' : 'au-row'}>
    <Icon name={icon}/>{text}{meta && <span className="sp-end">{meta}</span>}
  </div>
}
