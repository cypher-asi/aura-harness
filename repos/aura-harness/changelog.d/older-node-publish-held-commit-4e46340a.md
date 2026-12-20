### A ship from an older cloud node publishes a commit this computer already has

##### Fixed

- A branch shipped from a cloud machine whose node can't bundle it was refused ("the machine has nothing new ... not one origin has") when the project on this computer already held the shipped commit under some other ref that was never pushed, such as one made by hand. The hub now always reads the shipped commit's own object file from the machine, which shows the machine holds it, and publishes the branch; a commit the machine gives no file for is still published only when `origin` has it, and the refusal says why the file could not be read. It takes effect with the app; nothing changes on a machine.
