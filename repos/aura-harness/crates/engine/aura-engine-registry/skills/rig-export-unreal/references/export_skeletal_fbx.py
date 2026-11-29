"""Export an armature and the meshes it deforms as an FBX for Unreal.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b rig.blend --python export_skeletal_fbx.py -- --rig RIG_Arm --out /tmp/SK_Arm.fbx [--with-animation]
"""
import argparse
import os
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="export_skeletal_fbx")
    parser.add_argument("--rig", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--with-animation", action="store_true")
    return parser.parse_args(argv)


def skinned_meshes(rig):
    return [o for o in bpy.context.scene.objects if o.type == "MESH" and any(
        m.type == "ARMATURE" and m.object == rig for m in o.modifiers)]


def main():
    args = parse_args()
    rig = bpy.data.objects.get(args.rig)
    if rig is None or rig.type != "ARMATURE":
        print(f"export_skeletal_fbx: no armature named {args.rig!r}")
        sys.exit(1)
    meshes = skinned_meshes(rig)
    if not meshes:
        print(f"export_skeletal_fbx: no mesh is skinned to {rig.name}")
        sys.exit(1)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in [rig, *meshes]:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = rig
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    bpy.ops.export_scene.fbx(
        filepath=args.out,
        use_selection=True,
        object_types={"ARMATURE", "MESH"},
        add_leaf_bones=False,
        use_armature_deform_only=True,
        apply_scale_options="FBX_SCALE_ALL",
        mesh_smooth_type="FACE",
        bake_anim=args.with_animation,
        bake_anim_use_all_actions=args.with_animation,
        bake_anim_use_nla_strips=False,
        bake_anim_simplify_factor=0.0,
    )
    deform = sum(1 for b in rig.data.bones if b.use_deform)
    print(f"exported {args.out} ({os.path.getsize(args.out)} bytes): {rig.name}, {deform} deform bones, "
          f"meshes {[m.name for m in meshes]}")


if __name__ == "__main__":
    main()
