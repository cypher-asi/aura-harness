# Built-in permanent agents

AURA ships a set of permanent agents. Each is a Markdown file with YAML frontmatter, in
`crates/engine/aura-engine-registry/src/definitions/`, written once into the user's
agents folder (`<data dir>/agents/`). A user who edits or deletes one keeps their
version: a built-in is never added back or overwritten. A coordinator picks members from
these by their `description`.

## The 3D specialists

| Agent | For | Skills |
|---|---|---|
| `3d-artist` | Modeling, UVs, texturing and baking, PBR materials | modeling-basics, uv-unwrapping, pbr-materials, texture-baking, blender-python-basics, scene-validation, asset-naming |
| `tech-artist` | Shaders and node materials, Geometry Nodes tools, LODs, pipelines and batch jobs, export to engines | geometry-nodes-python, shader-nodes-python, lod-generation, asset-pipeline, blender-python-basics, scene-validation, asset-naming, export-to-unreal |
| `rigger` | Armatures, skin weights, IK/FK and controls, shape keys, rig and animation export | armature-basics, skin-weights, ik-fk-controls, shape-keys, rig-export-unreal, blender-python-basics, scene-validation |
| `unreal-dev` | C++ and editor Python in Unreal, asset import, materials, packaging | ue-python-editor, ue-cpp-module, ue-asset-import, ue-materials, ue-packaging, asset-naming |
| `render` | Lighting and cameras, Cycles, EEVEE and Unreal rendering, color management, batch and GPU renders | blender-render-settings, color-management, lighting-and-cameras, batch-renders, unreal-rendering, blender-python-basics |

The coordinator's rules route 3D work to them, and split a job that spans several.

### Versions and testing

- The Blender skills target **Blender 4.2 LTS and later**. Every script under their
  `references/` runs headless; `scripts/test_blender_skills.sh` runs them all against a
  Blender binary. They pass on 4.2.9 LTS and 4.5.9 LTS on Linux (Cycles on the CPU).
  Not tested: GPU rendering, and EEVEE rendering, which needs a GPU or an OpenGL/EGL
  context even with `-b`.
- The Unreal skills target **UE 5.4 and later** and are **untested**: they were written
  against the UE 5.4 documentation without an engine to run them. Their scripts are only
  checked to parse. Each one says so, and `unreal-dev` is told to check API names against
  the project's engine version.
- GPU renders on RunPod use the project's RunPod integration and stay within its spending
  limits (`docs/integrations.md`).

## Leads

A coordinator follows at most a few dozen members well: each one is a line of its turn's
`<members_now>` and a report in its inbox. `lead` lets a channel grow past that. The
coordinator `assign`s a large part of the work (a crate, a module, a feature area, named by
its paths) to a new member started from `lead`, and the lead runs that part with members of
its own, as a coordinator does: with `assign`, its own todos and `<open_todos>`, and its
own `<members_now>`.

- **Who answers to whom.** A member's row in the channel names the agent that started it
  (`parent`). A member started by a lead answers to the lead, any other to the coordinator
  (`channels::Teams`). Its reports, its holds and stuck commands go to that boss, its
  `<channel>` block names the boss as its coordinator, and it reaches only the boss and the
  members beside it. A coordinator or a lead assigns to, and reaches, only the members it
  runs, so neither can hand work to the other's.
- **What the coordinator sees.** One line per member it runs. A lead's line says how many
  work under it and how many of them are working (`LEA1 (lead): working on "Backend",
  leads 24 member(s), 9 working`), so a channel of a thousand members still takes a
  coordinator a few dozen lines.
- **What a lead can do.** The coordinator's tools for its own members (`LEAD_TOOLS`), and
  reads of the channel's merge queue and tasks; the queue's entries and the user's checkout
  stay with the coordinator. A lead runs on the hub, with no checkout of its own, whatever
  the channel's placement, since it only runs members. It is never offered to `task`, and
  can't be started on its own.
- **How a lead reports.** Its first turn's last words answer the assignment, so it says
  there what it started. Once its whole part has landed it sends the coordinator one report
  with `send_to_agent`, rather than relaying each member's.

The coordinator's rules have it split work of more than about eight independent pieces
into leads, each running up to about thirty members.

### Todos that name their paths

A todo can list the files or folders it changes (`paths` in `todo_write`; a trailing `/**`
or a glob stands for its folder). A todo whose paths overlap those of a todo in progress
waits for it: it isn't startable, and `<open_todos>` marks it `waits: <id> changes the same
paths` instead of `nobody on it`, so the coordinator doesn't start two members on the same
files and leave the merge queue a conflict. The coordinator's and leads' rules ask for
`paths` on every todo.

## Built-in skills

The skills the built-in agents use live in `crates/engine/aura-engine-registry/skills/`,
one folder per skill (`SKILL.md` and `references/`). They are compiled in, through a table
generated by `scripts/gen_bundled_skills.py`, and written to `<data dir>/skills-bundled/`
at start-up. The hub's skill loader reads that folder as its bundled directory, which has
the lowest precedence. To change a built-in skill for yourself, put a skill with the same
name in `~/.aura/skills/` or the workspace's `skills/`; the folder in the data directory
belongs to the runtime and is rewritten each start.

An agent's prompt lists only its skills' names and descriptions. It loads a skill in full,
or one of its reference files, with `load_skill` when the task needs it. About 1,000 to
1,150 tokens of skill index per 3D agent, instead of 4,000 to 4,750 for every skill in full.

After adding, removing or renaming a file under `skills/`, run
`python3 scripts/gen_bundled_skills.py`. The registry's tests fail while the table and the
folder disagree.

## Later

- A Blender MCP server (a live Blender session the agent drives through tool calls) would
  let these agents see the viewport and work interactively instead of through headless
  scripts. Not added yet.
