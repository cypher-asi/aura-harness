import { Draft } from '../components/Draft'

interface Question {
  q: string
  a: string
}

const QUESTIONS: readonly Question[] = [
  {
    q: 'What is Aura?',
    a: 'A runtime for AI agents. One agent or a whole channel of them take a task, think with a language model, act through tools and record every step in an append-only log you can read back.',
  },
  {
    q: 'Do I need an account?',
    a: 'No. The desktop and terminal UI start on a local model through Ollama. Signing in unlocks cloud models; you can also bring your own Claude or ChatGPT plan or OpenRouter credits.',
  },
  {
    q: 'What does "swarm" mean here?',
    a: 'Many agents working at once without stepping on each other: each agent has one writer, its own log and its own branch, and a merge queue lands their work on main one change at a time.',
  },
  {
    q: 'Is it safe to let agents run commands?',
    a: 'Every action passes through the agent\u2019s kernel, which decides whether it is allowed and records it. Approval levels (yolo, ask, strict) and session modes (agent, plan, ask, debug) limit what tools may do.',
  },
  {
    q: 'Which platforms does it run on?',
    a: 'Linux, macOS and Windows: it builds from source with Rust and LLVM/Clang (Linux also needs a couple of system packages). The headless server also ships as a container image.',
  },
  {
    q: 'Is it open source?',
    a: 'Yes, under the MIT license. The source, docs and changelog are on GitHub.',
  },
]

/** FAQ: short answers drawn from the harness's docs. */
export function Faq() {
  return (
    <>
      <Draft>Answers are drawn from the repo&apos;s docs and not yet reviewed for the site.</Draft>
      <dl className="faq">
        {QUESTIONS.map((item) => (
          <div className="faq__item" key={item.q}>
            <dt>{item.q}</dt>
            <dd>{item.a}</dd>
          </div>
        ))}
      </dl>
    </>
  )
}
