import type { ReactNode } from 'react'

interface SampleProps { title: string; children: ReactNode }

export function Sample({ title, children }: SampleProps) {
  return <><figcaption className="sp-caption">{title}</figcaption><div className="sp-sample">{children}</div></>
}
