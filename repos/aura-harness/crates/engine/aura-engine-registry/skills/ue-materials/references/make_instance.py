"""Make a Material Instance of a master material and set its textures from
a texture set. UNTESTED HERE: written against the UE 5.4 Python API docs;
Unreal wasn't available to run it. Syntax-checked with python3.

    UnrealEditor-Cmd Proj.uproject -run=pythonscript -script="make_instance.py" -- <master> <texture prefix> <instance path>

The master needs texture parameters named BaseColor, Normal and ORM.
"""
import sys

import unreal

MAPS = {"_D": "BaseColor", "_N": "Normal", "_ORM": "ORM"}


def main():
    args = [a for a in sys.argv[1:] if a.startswith("/Game")]
    if len(args) != 3:
        unreal.log_error("make_instance: give the master, the texture prefix and the instance path")
        return
    master_path, prefix, instance_path = args
    master = unreal.load_asset(master_path)
    if master is None:
        unreal.log_error(f"make_instance: no material at {master_path}")
        return
    folder, name = instance_path.rsplit("/", 1)
    tools = unreal.AssetToolsHelpers.get_asset_tools()
    instance = tools.create_asset(name, folder, unreal.MaterialInstanceConstant, unreal.MaterialInstanceConstantFactoryNew())
    edit = unreal.MaterialEditingLibrary
    edit.set_material_instance_parent(instance, master)
    for suffix, parameter in MAPS.items():
        texture = unreal.load_asset(prefix + suffix)
        if texture is None:
            unreal.log_warning(f"make_instance: no texture {prefix + suffix}")
            continue
        edit.set_material_instance_texture_parameter_value(instance, parameter, texture)
    edit.update_material_instance(instance)
    unreal.EditorAssetLibrary.save_asset(instance_path)
    unreal.log(f"make_instance: {instance_path} of {master_path}")


main()
