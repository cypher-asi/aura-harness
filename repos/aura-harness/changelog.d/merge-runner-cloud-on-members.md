### A merge runner on its cloud machine shows its cloud on MEMBERS

##### Fixed

- A channel's merge runner row (`MRU1`) on MEMBERS shows
  `☁` while it runs on its cloud runner, as a cloud agent's row does,
  lit while merges run. It showed no cloud, so a runner on
  `aura-queue-…` looked as if it ran on this computer. The supervisor
  runs beside the app and still shows none.
