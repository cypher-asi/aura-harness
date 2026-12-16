"""Build an armature with a root and a chain of deform bones, a control
bone, and bone collections. Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b --factory-startup --python build_chain_rig.py -- [--name RIG_Arm] [--bones 3]
        [--length 1.0] [--demo] [--save PATH]

--demo also makes a subdivided cylinder (SK_Arm) along the chain.
"""
import argparse
import sys

import bmesh
import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="build_chain_rig")
    parser.add_argument("--name", default="RIG_Arm")
    parser.add_argument("--bones", type=int, default=3)
    parser.add_argument("--length", type=float, default=1.0)
    parser.add_argument("--demo", action="store_true")
    parser.add_argument("--save")
    return parser.parse_args(argv)


def build(name, count, length):
    arm = bpy.data.armatures.new(name)
    rig = bpy.data.objects.new(name, arm)
    bpy.context.scene.collection.objects.link(rig)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")
    root = arm.edit_bones.new("root")
    root.head, root.tail = (0, 0, 0), (0, 0.3, 0)
    root.use_deform = False
    parent = root
    for i in range(count):
        bone = arm.edit_bones.new(f"chain_{i + 1:02d}")
        bone.head, bone.tail = (0, 0, i * length), (0, 0, (i + 1) * length)
        bone.parent = parent
        bone.use_connect = i > 0
        parent = bone
    ctrl = arm.edit_bones.new("chain_ik")
    ctrl.head, ctrl.tail = (0, 0, count * length), (0, 0.3, count * length)
    ctrl.parent, ctrl.use_deform = root, False
    pole = arm.edit_bones.new("chain_pole")
    pole.head, pole.tail = (0, -1.5, length * count / 2), (0, -1.8, length * count / 2)
    pole.parent, pole.use_deform = root, False
    bpy.ops.object.mode_set(mode="OBJECT")
    deform, controls = arm.collections.new("DEF"), arm.collections.new("CTRL")
    for bone in arm.bones:
        (deform if bone.use_deform else controls).assign(bone)
    return rig


def demo_mesh(rig, count, length):
    bpy.ops.mesh.primitive_cylinder_add(radius=0.2, depth=count * length, location=(0, 0, count * length / 2))
    mesh = bpy.context.active_object
    mesh.name = mesh.data.name = "SK_Arm"
    # Loop cuts need a 3D view; cut the vertical edges with bmesh instead.
    bm = bmesh.new()
    bm.from_mesh(mesh.data)
    vertical = [e for e in bm.edges if abs(e.verts[0].co.z - e.verts[1].co.z) > 1e-6]
    bmesh.ops.subdivide_edges(bm, edges=vertical, cuts=4 * count, use_grid_fill=True)
    bm.to_mesh(mesh.data)
    bm.free()
    bpy.ops.object.select_all(action="DESELECT")
    return mesh


def main():
    args = parse_args()
    rig = build(args.name, args.bones, args.length)
    collections = {c.name: [b.name for b in c.bones] for c in rig.data.collections}
    print(f"{rig.name}: {len(rig.data.bones)} bones, collections {collections}")
    if args.demo:
        mesh = demo_mesh(rig, args.bones, args.length)
        print(f"{mesh.name}: {len(mesh.data.vertices)} vertices")
    if args.save:
        bpy.ops.wm.save_as_mainfile(filepath=args.save)


if __name__ == "__main__":
    main()
