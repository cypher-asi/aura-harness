### Render Network in the render agent's skills

##### Added

- The `render` agent now picks Render Network for final Cycles, Octane and Redshift frames and RunPod for EEVEE, Unreal and anything custom. Its `batch-renders` skill packs the scene, test-renders a frame from the package, runs the estimate and says it before submitting, stays within the integration's limits, and checks frames before approving them. While Render's API isn't open to aura it works in assisted mode: it stops after the estimate and writes `renders/RENDER-NETWORK.md` with the file to upload, the job settings and the expected cost, for you to submit in Render's web app (`docs/render-network-and-vault.md`, phase R3).
