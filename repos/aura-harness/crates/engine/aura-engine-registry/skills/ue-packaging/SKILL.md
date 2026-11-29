---
name: ue-packaging
description: "Load when packaging, cooking or building an Unreal project for a platform: RunUAT BuildCookRun, build configurations, maps to cook, pak and IoStore, and reading packaging failures. UE 5.4+. Untested here: written against the UE 5.4 docs."
---
# Packaging Unreal projects (UE 5.4+)

Untested here: Unreal isn't available on the machine these skills were written on. Commands follow the UE 5.4 docs; check them against the project's version and say if something differs.

## From the command line
```
Engine\Build\BatchFiles\RunUAT.bat BuildCookRun -project="C:\Proj\MyGame.uproject" -noP4 -platform=Win64 -clientconfig=Development -build -cook -stage -pak -iostore -archive -archivedirectory="C:\Builds\MyGame"
```
On Linux and Mac it is `RunUAT.sh` with the same arguments (`-platform=Linux`, `-platform=Mac`).
- `-clientconfig`: `Development` for testing (logs, console), `Shipping` for release, `DebugGame` for debugging game code.
- `-map=/Game/Maps/L_Main+/Game/Maps/L_Menu` cooks only these maps; otherwise Project Settings > Packaging > List of maps to include (or all maps) decides.
- `-compressed` and `-iostore` are the defaults for shipping builds in 5.x; `-nodebuginfo` leaves out PDBs.
- `-server -serverconfig=Development` adds a dedicated server; needs a source-built engine.

## When packaging fails
Read the log from the first `Error:` line, not the last: `Engine\Programs\AutomationTool\Saved\Logs\` and the cook log. Common causes:
- A Blueprint or C++ compile error: build the editor target first and open the failing Blueprint.
- A missing or redirected asset: Fix Up Redirectors in the Content Browser, then cook again.
- An editor-only module used by game code: move the dependency to an editor module or guard it with `WITH_EDITOR`.
- Platform SDK missing or the wrong version: Platforms > Platform Manager / `Turnkey` lists what's installed.

## Hand-off
Report the platform and configuration, the archive folder, its size, the engine version, and whether it was run (launch the packaged build once when you can).
