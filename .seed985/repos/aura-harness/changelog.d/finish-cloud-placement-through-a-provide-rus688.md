### Cloud agents keep their machine when boxd can't be reached at start

##### Fixed

- A cloud agent stays placed on its machine when boxd's lookup fails or times out while the hub starts. Before, the hub treated the failed lookup as a missing machine: the agent ran here again and its unsynced work was lost. Now the hub takes the same machine back on the agent's next wake, turn or recall, and only boxd answering that the machine is gone brings the agent back here.
