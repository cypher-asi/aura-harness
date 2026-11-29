"""Export each mesh asset of the open file to its own FBX for Unreal.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python export_fbx.py -- --out-dir /tmp/export [--selected]

An asset is a mesh object that isn't a LOD (`_LOD1`...) or collision piece
(`UCX_`, `UBX_`, `USP_`, `UCP_`); those named after it go in its file.
Exits 1 when nothing was exported or an export failed.
"""
import argparse
import os
import re
import sys

import bpy

PIECE = re.compile(r"^(UCX|UBX|USP|UCP)_(?P<asset>.+?)_\d+$|^(?P<lod>.+?)_LOD(?P<n>\d+)$")


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="export_fbx")
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--selected", action="store_true", help="only selected objects")
    return parser.parse_args(argv)


def asset_of(name):
    match = PIECE.match(name)
    if not match:
        return name
    if match.group("asset"):
        return match.group("asset")
    return match.group("lod") if match.group("n") != "0" else name


def export(asset, objects, out_dir):
    bpy.ops.object.select_all(action="DESELECT")
    for obj in objects:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    path = os.path.join(out_dir, f"{asset}.fbx")
    bpy.ops.export_scene.fbx(
        filepath=path,
        use_selection=True,
        object_types={"MESH", "EMPTY"},
        apply_scale_options="FBX_SCALE_ALL",
        mesh_smooth_type="FACE",
        use_mesh_modifiers=True,
        bake_anim=False,
        add_leaf_bones=False,
    )
    return path


def main():
    args = parse_args()
    os.makedirs(args.out_dir, exist_ok=True)
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    if args.selected:
        meshes = [o for o in meshes if o.select_get()]
    groups = {}
    for obj in meshes:
        groups.setdefault(asset_of(obj.name), []).append(obj)
    written = [export(asset, objs, args.out_dir) for asset, objs in sorted(groups.items())]
    for path in written:
        print(f"exported {path} ({os.path.getsize(path)} bytes)")
    if not written:
        print("export_fbx: no mesh objects to export")
        sys.exit(1)


if __name__ == "__main__":
    main()
