import type { ReactNode } from 'react'

interface StateProps { label: string; children: ReactNode }

export function State({ label, children }: StateProps) {
  return <div className="sp-state"><div className="sp-label">{label}</div>{children}</div>
}
