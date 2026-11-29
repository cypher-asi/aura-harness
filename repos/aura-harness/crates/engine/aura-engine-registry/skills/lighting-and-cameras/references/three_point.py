"""Add three-point lighting and a tracked camera aimed at an object.
Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b scene.blend --python three_point.py -- --target Cube [--distance 4] [--focal 85]
        [--key-watts 300] [--save]
"""
import argparse
import math
import sys

import bpy
from mathutils import Vector


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="three_point")
    parser.add_argument("--target", default="Cube")
    parser.add_argument("--distance", type=float, default=4.0)
    parser.add_argument("--focal", type=float, default=85.0)
    parser.add_argument("--key-watts", type=float, default=300.0)
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def aim(obj, target):
    track = obj.constraints.new("TRACK_TO")
    track.target = target
    track.track_axis, track.up_axis = "TRACK_NEGATIVE_Z", "UP_Y"


def light(name, kind, watts, size, location, target):
    data = bpy.data.lights.new(name, kind)
    data.energy = watts
    if kind == "AREA":
        data.size = size
    obj = bpy.data.objects.new(name, data)
    obj.location = location
    bpy.context.scene.collection.objects.link(obj)
    aim(obj, target)
    return obj


def around(center, distance, degrees, height):
    angle = math.radians(degrees)
    return center + Vector((math.sin(angle) * distance, -math.cos(angle) * distance, height))


def main():
    args = parse_args()
    target = bpy.data.objects.get(args.target)
    if target is None:
        print(f"three_point: no object named {args.target!r}")
        sys.exit(1)
    center, d = target.location.copy(), args.distance
    light("LGT_Key", "AREA", args.key_watts, 1.5, around(center, d, -40, d * 0.6), target)
    light("LGT_Fill", "AREA", args.key_watts * 0.35, 2.0, around(center, d, 50, d * 0.3), target)
    light("LGT_Rim", "AREA", args.key_watts * 0.6, 1.0, around(center, d, 170, d * 0.7), target)
    cam_data = bpy.data.cameras.new("CAM_Main")
    cam_data.lens = args.focal
    cam_data.dof.use_dof = True
    cam_data.dof.focus_object = target
    cam_data.dof.aperture_fstop = 4.0
    cam = bpy.data.objects.new("CAM_Main", cam_data)
    # Far enough back that the focal length frames the object.
    cam.location = around(center, d * args.focal / 35.0, 0, d * 0.25)
    bpy.context.scene.collection.objects.link(cam)
    aim(cam, target)
    bpy.context.scene.camera = cam
    print(f"lit {target.name}: key {args.key_watts} W, fill, rim; camera {args.focal} mm at {tuple(round(v, 2) for v in cam.location)}")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()
