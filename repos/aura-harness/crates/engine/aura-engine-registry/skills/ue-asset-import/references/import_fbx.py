"""Import every .fbx in a folder as static meshes. UNTESTED HERE: written
against the UE 5.4 Python API docs; Unreal wasn't available to run it.
Syntax-checked with python3.

    UnrealEditor-Cmd Proj.uproject -run=pythonscript -script="import_fbx.py" -- <source folder> /Game/Props
"""
import os
import sys

import unreal


def options():
    ui = unreal.FbxImportUI()
    ui.set_editor_property("import_mesh", True)
    ui.set_editor_property("import_as_skeletal", False)
    ui.set_editor_property("import_materials", True)
    ui.set_editor_property("import_textures", False)
    ui.set_editor_property("import_animations", False)
    mesh = ui.static_mesh_import_data
    mesh.set_editor_property("combine_meshes", False)
    mesh.set_editor_property("generate_lightmap_u_vs", True)
    mesh.set_editor_property("auto_generate_collision", False)
    mesh.set_editor_property("import_mesh_lo_ds", True)
    mesh.set_editor_property("import_uniform_scale", 1.0)
    return ui


def task(source, destination):
    t = unreal.AssetImportTask()
    t.set_editor_property("filename", source)
    t.set_editor_property("destination_path", destination)
    t.set_editor_property("automated", True)
    t.set_editor_property("replace_existing", True)
    t.set_editor_property("save", True)
    t.set_editor_property("options", options())
    return t


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("-")]
    if len(args) < 2:
        unreal.log_error("import_fbx: give a source folder and a /Game destination")
        return
    source, destination = args[-2], args[-1]
    files = sorted(os.path.join(source, f) for f in os.listdir(source) if f.lower().endswith(".fbx"))
    tasks = [task(f, destination) for f in files]
    unreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks(tasks)
    for t in tasks:
        imported = list(t.get_editor_property("imported_object_paths"))
        level = unreal.log if imported else unreal.log_error
        level(f"import_fbx: {os.path.basename(t.filename)} -> {imported or 'nothing'}")


main()
