### Pick XYOLO for agents on this machine and on cloud machines

##### Changed

- XYOLO is now an approval level: the approval button's dropdown, `/approval xyolo` and `AURA_TUI_APPROVAL=xyolo` select it. At `xyolo` nothing asks and commands are not confined to the agent's folder, even where Landlock is unavailable. Shift+Tab never steps to it, and picking it warns what it allows.
- An agent placed on a cloud machine can have its approval level switched instead of failing with "No open session to change the mode of". Its machine already runs as at `xyolo`; another level is noted and applies once the agent is back on this machine.
- The signed, scoped `--xyolo-root` headless grant is unchanged.
