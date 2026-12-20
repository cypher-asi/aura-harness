### Work on managed cloud machines is saved again

##### Fixed

- Every checkpoint of a member on a managed cloud machine failed with "managed repository recovery access unavailable or unverified": the app showed "work couldn't be saved", kept the member instead of archiving it, and commits made there had no saved copy until they shipped. The machine's node could only save through a recovery broker on its host that no cloud image installs. The app now reads the member's branch and uncommitted files off the machine itself and pushes the checkpoint from the project on this computer, with your own git credentials, to the same `refs/aura/wip/<member>/<branch>` a local member's checkpoint goes to. It works on machines already running, older nodes included, once the app is rebuilt and restarted; nothing changes on a machine. Files it leaves on the machine (over the size limit, or `.env` files) are named as skipped.
- A member placed on a freshly seeded managed machine while a checkpoint of its work is on `origin` is told so at its next turn, instead of starting over without knowing. Restoring a checkpoint onto a managed machine is still not possible.
