import { Draft } from '../components/Draft'

interface Principle {
  title: string
  text: string
}

// The four principles are the harness README's; the opening is draft copy.
const PRINCIPLES: readonly Principle[] = [
  {
    title: 'Every agent keeps its own audit log.',
    text: 'One append-only log per agent. Nothing is edited or deleted, so any agent\u2019s history can be read back from its log alone.',
  },
  {
    title: 'Every action goes through the agent\u2019s kernel.',
    text: 'Model calls, tool calls and spawning helper agents all pass through one checkpoint that decides whether they are allowed and records them.',
  },
  {
    title: 'One writer per agent; separate agents run in parallel.',
    text: 'Only one task advances a given agent at a time, so its log stays in order, while unrelated agents run concurrently.',
  },
  {
    title: 'The wire API is the contract.',
    text: 'Outside apps talk to Aura over HTTP and WebSocket. The Rust crates are internal packaging, not a public library.',
  },
]

/** PHILOSOPHY: the harness's principles, with a draft opening. */
export function Philosophy() {
  return (
    <>
      <Draft>The opening paragraph is placeholder copy; the principles are the README&apos;s.</Draft>
      <p className="lead">
        Intelligence that works in a swarm has to be trusted one step at a time. Aura makes every
        step visible, every action accountable and every agent replaceable, so many of them can
        work at once and you can still say exactly what happened.
      </p>
      <ol className="principles">
        {PRINCIPLES.map((principle) => (
          <li key={principle.title}>
            <h3>{principle.title}</h3>
            <p>{principle.text}</p>
          </li>
        ))}
      </ol>
    </>
  )
}
