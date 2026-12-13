### GPT-6.3 Astra in the ChatGPT plan's model list

##### Fixed

- `/model` and the model picker list GPT-6.3 Astra for a ChatGPT plan.
  Codex lists only the models the asking Codex release can run, and
  Aura asked as Codex 0.172.0, while GPT-6.3 Astra needs 0.177.0. Plan
  calls now identify as Codex 0.177.4, so `/model chatgpt` and
  `/model astra` pick GPT-6.3 Astra, and Gate's frontier work moves to
  it from GPT-6.2 Astra at the same list price.

##### Added

- `AURA_CODEX_CLIENT_VERSION` names a newer Codex release for ChatGPT
  plan calls to identify as, so a model OpenAI gates on a newer Codex
  shows in the list without a new Aura. Values that are malformed or
  not newer than the built-in release are ignored.

##### Changed

- Until the ChatGPT plan's list first loads, the built-in list offers
  GPT-6.3 Astra in place of GPT-6.2 Astra. GPT-6.3 Astra has its list
  price ($8 in, $40 out per million tokens).
