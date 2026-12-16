"""List the assets under a folder by class and flag names without the
expected prefix. UNTESTED HERE: written against the UE 5.4 Python API docs;
Unreal wasn't available to run it. Syntax-checked with python3.

    UnrealEditor-Cmd Proj.uproject -run=pythonscript -script="list_assets.py" -- /Game/Props
"""
import sys

import unreal

PREFIXES = {
    "StaticMesh": "SM_",
    "SkeletalMesh": "SK_",
    "Skeleton": "SKEL_",
    "AnimSequence": "A_",
    "Material": "M_",
    "MaterialInstanceConstant": "MI_",
    "Texture2D": "T_",
    "Blueprint": "BP_",
    "World": "L_",
}


def main():
    root = next((a for a in sys.argv[1:] if a.startswith("/Game")), "/Game")
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    assets = registry.get_assets_by_path(root, recursive=True)
    flagged = 0
    for data in assets:
        name = str(data.asset_name)
        kind = str(data.asset_class_path.asset_name)
        prefix = PREFIXES.get(kind)
        ok = prefix is None or name.startswith(prefix)
        flagged += not ok
        unreal.log(f"{'   ' if ok else 'BAD'} {kind:28} {data.package_name}")
    unreal.log(f"list_assets: {len(assets)} asset(s) under {root}, {flagged} misnamed")


main()
