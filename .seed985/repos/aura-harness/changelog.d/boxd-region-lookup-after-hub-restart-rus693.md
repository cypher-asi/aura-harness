### Cloud agents keep their machine after the boxd region setting changes

##### Fixed

- A cloud agent whose machine was made in another boxd region than `BOXD_REGION` now names stays on that machine when aura restarts. Before, the restarted hub asked for the machine in the region set now, boxd answered that it had no such machine there, and the agent ran here again, leaving its machine and unsynced work behind. Each placement now keeps its machine's region and the hub looks the machine up there; placements from before this are also looked for in the home region before their machine counts as gone, and get their region recorded once found.
