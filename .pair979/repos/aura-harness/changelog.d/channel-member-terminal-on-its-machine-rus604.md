### Fixed

- A command typed in a cloud agent's TERMINAL tab, such as a channel member's on its cloud machine, now shows its output in the terminal and lets the prompt go when it ends. Before, the output went to the agent's CHAT as a message and the terminal stayed on "Running..." with nothing in it. The command still runs on the agent's own machine, in its project folder. Commands typed for an agent spawned on another cloud agent's machine now end in the terminal with the reason they can't run there.
