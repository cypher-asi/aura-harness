"""Bind, limit, normalize and check a skinned mesh's weights.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b rig.blend --python check_weights.py -- --mesh SK_Arm --rig RIG_Arm
        [--bind] [--max-influences 4] [--strict] [--save]

Only the armature's deform bones count as influences.
"""
import argparse
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="check_weights")
    parser.add_argument("--mesh", required=True)
    parser.add_argument("--rig", required=True)
    parser.add_argument("--bind", action="store_true", help="parent with automatic weights first")
    parser.add_argument("--max-influences", type=int, default=4)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def bind(mesh, rig):
    bpy.ops.object.select_all(action="DESELECT")
    mesh.select_set(True)
    rig.select_set(True)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.parent_set(type="ARMATURE_AUTO")


def fix_weights(mesh, deform, limit):
    """Keep the `limit` largest deform influences of each vertex, normalized."""
    groups = {g.index: g for g in mesh.vertex_groups if g.name in deform}
    unweighted = 0
    for vertex in mesh.data.vertices:
        weights = sorted(((g.weight, g.group) for g in vertex.groups if g.group in groups and g.weight > 0), reverse=True)
        kept, dropped = weights[:limit], weights[limit:]
        for _, index in dropped:
            groups[index].remove([vertex.index])
        total = sum(w for w, _ in kept)
        if total <= 0:
            unweighted += 1
            continue
        for weight, index in kept:
            groups[index].add([vertex.index], weight / total, "REPLACE")
    return unweighted


def main():
    args = parse_args()
    mesh, rig = bpy.data.objects.get(args.mesh), bpy.data.objects.get(args.rig)
    if mesh is None or rig is None or rig.type != "ARMATURE":
        print("check_weights: --mesh and --rig must name a mesh and an armature")
        sys.exit(1)
    if args.bind:
        bind(mesh, rig)
    deform = {b.name for b in rig.data.bones if b.use_deform}
    unweighted = fix_weights(mesh, deform, args.max_influences)
    stray = [g.name for g in mesh.vertex_groups if g.name not in deform]
    print(f"{mesh.name}: {len(mesh.data.vertices)} vertices, {unweighted} unweighted, "
          f"at most {args.max_influences} influences, groups not on deform bones: {stray}")
    if args.save:
        bpy.ops.wm.save_mainfile()
    if args.strict and unweighted:
        sys.exit(1)


if __name__ == "__main__":
    main()
