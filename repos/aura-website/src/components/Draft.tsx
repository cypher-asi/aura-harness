import type { ReactNode } from 'react'

interface DraftProps {
  /** What was guessed, shown after the DRAFT tag. */
  children: ReactNode
}

/** Marks content written as a placeholder: a guess waiting for a real answer. */
export function Draft({ children }: DraftProps) {
  return (
    <p className="draft" role="note">
      <span className="draft__tag">DRAFT</span>
      <span>{children}</span>
    </p>
  )
}
