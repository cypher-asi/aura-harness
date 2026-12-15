### Node tokens open only their role's routes, and agents' last a day

##### Security

- A claim names the machine's role: an agent's node refuses the merge
  queue and build routes, a build provider's the queue's (403), and a
  runner opens both (`docs/cloud-isolation.md` I6). A claim from an
  older hub opens every route, as before.
- An agent machine's node token stops opening anything after 24 hours.
  The hub claims an awake, idle machine again after 20 hours, and any
  machine at its next wake once its claim is that old. The runner's and
  the build provider's tokens don't expire yet.
