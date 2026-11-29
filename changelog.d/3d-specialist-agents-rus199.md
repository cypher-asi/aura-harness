### Five 3D specialist agents

##### Added

- Built-in permanent agents for 3D work: `3d-artist`, `tech-artist`,
  `rigger`, `unreal-dev` and `render`, and coordinators route 3D work to
  them.
- 27 short skills ship with them, built in and loaded only when a task
  needs one, each pinned to Blender 4.2+ LTS or UE 5.4+. Their Blender
  scripts are tested headless on Blender 4.2.9 and 4.5.9 LTS
  (`scripts/test_blender_skills.sh`). The Unreal ones are marked
  untested. See `docs/agents.md`.
- Built-in skills are written to `<data dir>/skills-bundled/` at start;
  a skill of the same name in `~/.aura/skills` replaces one.
