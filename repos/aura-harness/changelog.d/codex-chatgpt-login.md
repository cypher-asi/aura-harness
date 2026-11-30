### ChatGPT plans sign in through Codex

##### Changed

- `/login chatgpt` and `aura login chatgpt` use Codex's public sign-in:
  the browser returns on `127.0.0.1` ports 1455 and 1457, and `--paste`
  shows a device code and waits for approval instead of asking for a
  pasted authorization code. Plan calls go to the Codex Responses API
  on `chatgpt.com`, with the account id Codex requires. A ChatGPT link
  from the previous sign-in asks you to sign in again.
- Before that sign-in, Aura says OpenAI's terms may not allow a ChatGPT
  plan to be used outside Codex, the same kind of notice Claude plan
  sign-in already shows.
