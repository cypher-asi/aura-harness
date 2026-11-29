---
name: ue-python-editor
description: "Load before writing or running Python in the Unreal Editor: enabling the plugin, the `unreal` module, editor subsystems, the asset registry, running scripts headless from the command line, and logging. UE 5.4+. Untested here: written against the UE 5.4 docs."
---
# Unreal Editor Python (UE 5.4+)

Untested here: Unreal isn't available on the machine these skills were written on. The API follows the UE 5.4 Python reference (`Help > Python API` in the editor, or the docs); check names against the project's version and say if something differs.

## Setup
- Enable the Python Editor Script Plugin (Edit > Plugins), restart. Scripts run in the editor only, never in a packaged game.
- Run a file in the editor: Output Log > Cmd: `py "C:/path/script.py"`, or File > Execute Python Script.
- Headless: `UnrealEditor-Cmd <Project>.uproject -run=pythonscript -script="C:/path/script.py"` (no level loaded), or `UnrealEditor-Cmd <Project>.uproject -ExecutePythonScript="C:/path/script.py" -unattended -nosplash` (full editor, then quit with `unreal.SystemLibrary.quit_editor()`).
- Startup scripts: `Content/Python/init_unreal.py` runs when the editor starts.

## The API, current names
- Prefer editor subsystems over the older static libraries:
  `unreal.get_editor_subsystem(unreal.EditorAssetSubsystem)` (assets), `unreal.EditorActorSubsystem` (actors in the level), `unreal.LevelEditorSubsystem` (load and save levels), `unreal.UnrealEditorSubsystem` (world, viewport camera).
- Asset registry for queries without loading: `unreal.AssetRegistryHelpers.get_asset_registry().get_assets_by_path("/Game/Props", recursive=True)`.
- Paths are package paths: `/Game/Props/SM_Crate` (the object path is `/Game/Props/SM_Crate.SM_Crate`).
- Properties: `asset.get_editor_property("name")`, `asset.set_editor_property("name", value)`.
- Log with `unreal.log`, `unreal.log_warning`, `unreal.log_error`; they show in the Output Log and the command-line log.
- Long loops: `with unreal.ScopedSlowTask(len(items), "Working") as task:` and `task.enter_progress_frame(1)`; check `task.should_cancel()`.
- Save what you change: `unreal.EditorAssetLibrary.save_asset(path)` or the asset subsystem's `save_loaded_assets`.

`references/list_assets.py` lists the assets under a folder by class and flags names that don't follow the prefixes in `asset-naming`:
```
UnrealEditor-Cmd Proj.uproject -run=pythonscript -script="list_assets.py" -- /Game/Props
```
