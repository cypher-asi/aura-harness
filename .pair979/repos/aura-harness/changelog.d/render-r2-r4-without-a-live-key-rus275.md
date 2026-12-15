### Render Network transfers, built ahead of Render's API

##### Added

- Render Network can now upload a scene and download a job's frames, built and tested against a stand-in while Render's job API stays closed to aura. `render_network_upload_scene` checks a `.zip` or `.orbx` in the agent's workspace (a Cycles ZIP needs its `.blend` at the top level) and the `max_upload_gb` limit, then uploads it in 64 MiB parts in the background. `render_network_download_outputs` fetches a job's approved frames into `renders/<job id>/`, skips frames already there, and is refused over `max_download_gb` or the free disk. `render_network_transfer_status` shows where they are, and the agent gets a line in its chat when one ends. The tools are offered once a backend speaking Render's API is in; until then agents still get only the estimate (`docs/render-network-and-vault.md`, phase R2).

##### Changed

- Without a Render Network token, the integration's status and every Render Network tool call and Test now say "Render API key not set" at once.
