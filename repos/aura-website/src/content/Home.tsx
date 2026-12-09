import { CONTAINER_IMAGE, HARNESS_BLOB_URL, RELEASES_URL, REPO_URL } from '../links'

/** HOME: what Aura is and how to get it. Facts from the harness's README. */
export function Home() {
  return (
    <>
      <p className="lead">
        Aura is an agentic harness for swarm super intelligence: a runtime where many AI agents
        plan, build and ship together, each one auditable step by step.
      </p>
      <p>
        You give an agent a task. It thinks with a language model, acts through tools (reading and
        writing files, running commands, calling services) and writes every step it takes to its
        own permanent log, so afterwards you can read exactly what it saw, decided and did. Many
        agents run at the same time without getting in each other's way: put them in a channel and
        they split the work, each on its own branch, and a merge queue lands it on main.
      </p>
      <p>
        Use it from the desktop window, from the same UI in your terminal, or run it as a headless
        server that other apps drive over HTTP and WebSocket. It starts on a local model, with no
        account needed.
      </p>

      <h3>Download</h3>
      <p>
        Builds are published on the{' '}
        <a href={RELEASES_URL} target="_blank" rel="noreferrer">
          GitHub releases page
        </a>{' '}
        of <code>cypher-asi/aura-harness</code>. Until the first release is cut there, run it from
        source:
      </p>
      <pre className="code">
        <code>{`git clone ${REPO_URL}.git
cd aura-harness/repos/aura-harness
ollama pull qwen3:4b        # the default local model
cargo run                   # the desktop window
cargo run -- --terminal     # the same UI in this terminal`}</code>
      </pre>
      <p>
        The headless server is also a container image:{' '}
        <code>docker pull {CONTAINER_IMAGE}:latest</code>. You need Rust and LLVM/Clang to build;
        see{' '}
        <a href={`${HARNESS_BLOB_URL}/docs/running.md`} target="_blank" rel="noreferrer">
          running
        </a>{' '}
        for the rest.
      </p>
    </>
  )
}
