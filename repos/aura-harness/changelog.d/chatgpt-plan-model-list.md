### Every ChatGPT plan model in /model, and short names that find them

##### Added

- `/model` lists every model Codex offers your ChatGPT plan, in Codex's
  order, instead of a built-in GPT-5.4 the plan no longer serves. The
  list loads with the other plan lists, is kept in
  `AURA_HOME/chatgpt_models.json` for when it can't load, and gives each
  model the context window Codex uses.
- `/model chatgpt` and `/model astra` pick your ChatGPT plan's strongest
  model, GPT-6.2 Astra; `/model sol`, `/model terra` and `/model luna`
  pick the newest of those lines, and `/model sol 6.1` that version.
  A short name ranks a model line by its newest version, so `/model sol`
  is GPT-6.2 Sol, not GPT-5.6 Sol, the strongest model of its generation.

##### Changed

- GPT-6 models are tiered by line: Astra is frontier, Sol standard,
  Terra and Luna fast. With a ChatGPT plan linked, Gate can start work
  on GPT-6.2 Sol and easy work on GPT-6 Luna when they cost less than
  your other models of their tier. GPT-6.2 Astra and Sol now have list
  prices, so Gate no longer routes work to the GPT-6 and 6.1 versions
  they replace; you can still pick those yourself.
- A short name in `/model` or `--model` that matches no model is
  refused, instead of being sent to aura-router as a model id.

##### Fixed

- ChatGPT plan calls identify as Codex 0.172.0, which the plan's newest
  models require.
- When your selected ChatGPT model is no longer on the plan's list, the
  chat says so and names the model `/model chatgpt` picks, and ChatGPT's
  "model is not supported" refusal says how to pick one it serves.
