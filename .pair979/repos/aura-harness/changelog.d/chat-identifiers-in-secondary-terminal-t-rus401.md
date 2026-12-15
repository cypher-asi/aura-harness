### Identifiers in chat read as secondary terminal text

##### Changed

- Agent codes and names, file paths, branch names, commit hashes, queue
  ids (`q1061`), PR numbers (`#424`) and inline code in chat messages
  are drawn in the monospace terminal face in the secondary gray, the
  way the chat's system lines read, instead of the teal accent (agent
  codes) or a shaded cell (inline code). Agent codes stay clickable; the
  hovered one is underlined in its own gray.
- Agent names with a digit in them (`rust-engineer #401`) are links to
  their agent too.
- Detection goes by shape and leaves ordinary words (`and/or`, `e.g.`,
  `v1.2.3`, `example.com`, plain numbers) as prose.
