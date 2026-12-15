### Cloud members' media plays in the app, and agents can generate media

##### Added

- Agents now have `generate_image`, `generate_video` and
  `generate_3d_model`. The system prompt advertised them before, but they
  did not exist. They use the providers Aura's gateway already runs:
  GPT Image or Gemini for images, Veo 3.1 Fast or Seedance for video, and
  Tripo for image-to-3D. Each result is kept in Aura's media store, and
  the agent gets a link that plays in the app. A member on this computer
  also gets the file in its workspace under `generated/`.
- A cloud member's `publish_media`, and its generate tools, now run on
  the hub that placed it, signed in as you, because the machine holds no
  key of its own. The hub copies the file off the machine 4 MiB at a
  time, so a cloud member's video plays in the desktop app from its
  link. Before, media made on a cloud machine could not be watched in
  the app.
