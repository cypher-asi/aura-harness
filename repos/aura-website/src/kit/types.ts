export interface Chapter {
  id: string
  title: string
  intro: string
  rows: readonly (readonly [label: string, rule: string])[]
  source: string
  kind?: 'Example' | 'Adaptation' | 'Verification'
}

// Names carry the unit where a group mixes dimensions.
export interface Tokens {
  readonly [name: string]: number | string | Tokens
}
