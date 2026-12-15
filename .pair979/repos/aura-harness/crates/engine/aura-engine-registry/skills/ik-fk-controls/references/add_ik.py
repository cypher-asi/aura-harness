"""Add an IK constraint with a pole and an IK/FK switch property.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b rig.blend --python add_ik.py -- --rig RIG_Arm --bone chain_03
        --target chain_ik --pole chain_pole [--chain 2] [--save]

The switch is a custom property `ik_fk` on the target bone (1 = IK, 0 = FK)
that drives the constraint's influence. Moves the target to check the
chain follows, then puts it back.
"""
import argparse
import math
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="add_ik")
    parser.add_argument("--rig", required=True)
    parser.add_argument("--bone", required=True, help="last bone of the IK chain")
    parser.add_argument("--target", required=True)
    parser.add_argument("--pole")
    parser.add_argument("--chain", type=int, default=2)
    parser.add_argument("--pole-angle", type=float, default=-90.0, help="degrees")
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def add_ik(rig, args):
    pose = rig.pose.bones
    ik = pose[args.bone].constraints.new("IK")
    ik.name = "IK"
    ik.target, ik.subtarget = rig, args.target
    if args.pole:
        ik.pole_target, ik.pole_subtarget = rig, args.pole
        ik.pole_angle = math.radians(args.pole_angle)
    ik.chain_count = args.chain
    control = pose[args.target]
    control["ik_fk"] = 1.0
    control.id_properties_ui("ik_fk").update(min=0.0, max=1.0, description="1 = IK, 0 = FK")
    driver = ik.driver_add("influence").driver
    driver.type = "SCRIPTED"
    var = driver.variables.new()
    var.name = "ik"
    var.targets[0].id = rig
    var.targets[0].data_path = f'pose.bones["{args.target}"]["ik_fk"]'
    driver.expression = "ik"
    return ik


def tip_moves(rig, args):
    """Whether the chain's tip follows the target when the target moves."""
    bone, control = rig.pose.bones[args.bone], rig.pose.bones[args.target]
    bpy.context.view_layer.update()
    before = (rig.matrix_world @ bone.tail).copy()
    control.location.x += 0.5
    bpy.context.view_layer.update()
    after = (rig.matrix_world @ bone.tail).copy()
    control.location.x -= 0.5
    bpy.context.view_layer.update()
    return (after - before).length > 1e-3


def main():
    args = parse_args()
    rig = bpy.data.objects.get(args.rig)
    if rig is None or rig.type != "ARMATURE":
        print(f"add_ik: no armature named {args.rig!r}")
        sys.exit(1)
    missing = [n for n in (args.bone, args.target, args.pole) if n and n not in rig.pose.bones]
    if missing:
        print(f"add_ik: no bones {missing}")
        sys.exit(1)
    add_ik(rig, args)
    if not tip_moves(rig, args):
        print("add_ik: the chain doesn't follow its target")
        sys.exit(1)
    print(f"IK on {args.bone} ({args.chain} bones) to {args.target}, pole {args.pole}, switch {args.target}['ik_fk']")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()
