### Generated media is kept in Aura's media store and plays from a chat link

##### Added

- Agents on this computer have a `publish_media` tool. It keeps a video,
  sound, image or 3D model they made (up to 256 MiB) in Aura's media
  store at aura-api, in 4 MiB parts, and returns a link such as
  `[clip.mp4](aura-media:…)` for their reply or channel post. Before,
  generated media stayed on the computer that made it, so other devices
  and members could not watch it.
- Clicking an `aura-media:` link in the chat fetches the file into the
  app's media cache, checked part by part and against its SHA-256, and
  opens its card in the file view. From there Enter, `o` or a click
  plays it in the system player. A second click opens the cached copy
  at once.

##### Changed

- Media detection (formats, signatures, content types) moved to
  `aura_core_types::media`, so the file view, the tool and the app agree
  on what counts as media.
