### Renew cloud hub access from the desktop app

##### Added

- **Renew cloud hub access** on a cloud coordinator's right-click menu
  (and `/cloud renew-hub`): the app extends your cloud hub's grant with
  your sign-in, so a hub granted before GitHub went through aura-api gets
  `hub:github` and pushes again, with no terminal command. The
  coordinator's chat says how it went; a revoked or expired grant is
  named as needing a new hub.
- The app renews it quietly too when you run `/github connect` on your
  computer, or flip a coordinator's switch to Cloud while your cloud hub
  runs.

##### Changed

- A cloud hub refused GitHub tokens for a missing scope now says to use
  Renew cloud hub access instead of asking for a new grant.
