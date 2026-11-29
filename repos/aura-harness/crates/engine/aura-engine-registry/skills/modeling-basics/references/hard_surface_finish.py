"""Finish hard-surface meshes: a bevel, Smooth by Angle, a weighted normal.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b asset.blend --python hard_surface_finish.py -- [--object NAME] [--angle 30] [--width 0.01] [--save]

Modifiers stay live; nothing is applied. --save saves the open file.
"""
import argparse
import math
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="hard_surface_finish")
    parser.add_argument("--object", help="only this object")
    parser.add_argument("--angle", type=float, default=30.0, help="degrees")
    parser.add_argument("--width", type=float, default=0.01, help="bevel width in meters")
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def finish(obj, angle, width):
    bevel = obj.modifiers.get("Bevel") or obj.modifiers.new("Bevel", "BEVEL")
    bevel.width = width
    bevel.segments = 2
    bevel.limit_method = "ANGLE"
    bevel.angle_limit = angle
    bevel.harden_normals = True
    with bpy.context.temp_override(object=obj, active_object=obj, selected_objects=[obj], selected_editable_objects=[obj]):
        bpy.ops.object.shade_smooth_by_angle(angle=angle, keep_sharp_edges=True)
    weighted = obj.modifiers.get("WeightedNormal") or obj.modifiers.new("WeightedNormal", "WEIGHTED_NORMAL")
    weighted.keep_sharp = True


def main():
    args = parse_args()
    angle = math.radians(args.angle)
    targets = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    if args.object:
        targets = [o for o in targets if o.name == args.object]
        if not targets:
            print(f"hard_surface_finish: no mesh named {args.object!r}")
            sys.exit(1)
    for obj in targets:
        finish(obj, angle, args.width)
        print(f"finished {obj.name}: {[m.type for m in obj.modifiers]}")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()
