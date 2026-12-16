interface Feature {
  name: string
  text: string
}

const FEATURES: readonly Feature[] = [
  {
    name: 'Swarms in channels',
    text: 'Put agents in a channel with a coordinator. They plan the work, build it and ship it, each task on its own branch, with no plan to approve and no merge to press.',
  },
  {
    name: 'A merge queue built in',
    text: 'Pushes land on main one at a time through the branch\u2019s GitHub PR, tested merged with the latest main. A failing change stays open with the reason sent back to its agent.',
  },
  {
    name: 'Gate, the model router',
    text: 'The default model, gate, picks a model for every turn by expected total cost and its record on that kind of work, and moves a failed attempt up to a stronger model.',
  },
  {
    name: 'An audit log per agent',
    text: 'Each agent has one append-only log. Nothing is edited or deleted, so its whole history can be read back from the log alone.',
  },
  {
    name: 'One kernel for every action',
    text: 'Model calls, tool calls and spawned helpers all pass through the agent\u2019s kernel, which decides whether they are allowed and records them.',
  },
  {
    name: 'Local first, cloud when you want',
    text: 'Starts on a local model with no account. Sign in for cloud models, or bring a Claude or ChatGPT plan or OpenRouter credits.',
  },
  {
    name: 'Desktop, terminal, server',
    text: 'The same UI in a desktop window or your terminal, or a headless server that other apps drive over HTTP and WebSocket.',
  },
  {
    name: 'Modes and approvals',
    text: 'Sessions run in agent, plan, ask or debug mode; approval levels yolo, ask and strict decide what runs without asking.',
  },
]

/** FEATURES: what the harness does today, from its README and docs. */
export function Features() {
  return (
    <ul className="features">
      {FEATURES.map((feature) => (
        <li className="features__item" key={feature.name}>
          <h3>{feature.name}</h3>
          <p>{feature.text}</p>
        </li>
      ))}
    </ul>
  )
}
