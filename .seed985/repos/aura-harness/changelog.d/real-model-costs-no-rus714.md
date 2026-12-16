### Session cost prices every model aura runs

##### Fixed

- The session cost under the input shows a dollar amount for every
  model aura offers or routes to, instead of `$0.42+?`. One price table
  in `aura-model` now covers Anthropic, OpenAI, Google Gemini, xAI Grok,
  Kimi, DeepSeek, GLM, MiniMax, Qwen and gpt-oss, with input, output,
  cache write and cache read prices and their sources.
- A model id the table does not list is priced as its closest relative
  (a dated snapshot, a `-preview` or `-codex` variant, a Fireworks path,
  or the nearest version of the same model line). Only an id with no
  such relative stays unpriced, and it is logged once so it can be added.
