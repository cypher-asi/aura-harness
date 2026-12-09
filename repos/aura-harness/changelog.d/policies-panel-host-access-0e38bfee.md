### The POLICIES tab shows a local channel agent's host access

##### Fixed

- At `yolo` or `xyolo`, a channel agent running on this computer has your full filesystem access, but its POLICIES tab still said its commands were "confined to the folder". Its Commands line now reads "unconfined · commands and files reach anything you can", flagged, and switches back when the agent goes to `ask` or `strict`. Every other agent's tab, cloud agents included, reads as before.
