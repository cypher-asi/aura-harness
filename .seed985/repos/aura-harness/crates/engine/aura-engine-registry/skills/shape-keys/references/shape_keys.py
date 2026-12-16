"""Add a Basis and a shape key that pushes vertices along their normals,
optionally driven by a custom property. Tested on Blender 4.2.9 LTS and 4.5 LTS.

    blender -b scene.blend --python shape_keys.py -- [--object Cube] [--key Puff] [--offset 0.1]
        [--driver-object Cube --driver-prop puff] [--save]
"""
import argparse
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="shape_keys")
    parser.add_argument("--object", default="Cube")
    parser.add_argument("--key", default="Puff")
    parser.add_argument("--offset", type=float, default=0.1)
    parser.add_argument("--driver-object", help="object holding the custom property")
    parser.add_argument("--driver-prop", default="puff")
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def add_key(obj, name, offset):
    if obj.data.shape_keys is None:
        obj.shape_key_add(name="Basis", from_mix=False)
    key = obj.shape_key_add(name=name, from_mix=False)
    for vertex, point in zip(obj.data.vertices, key.data):
        point.co = vertex.co + vertex.normal * offset
    return key


def drive(key, holder, prop):
    holder[prop] = 0.0
    holder.id_properties_ui(prop).update(min=0.0, max=1.0)
    driver = key.driver_add("value").driver
    driver.type = "AVERAGE"
    var = driver.variables.new()
    var.targets[0].id = holder
    var.targets[0].data_path = f'["{prop}"]'


def main():
    args = parse_args()
    obj = bpy.data.objects.get(args.object)
    if obj is None or obj.type != "MESH":
        print(f"shape_keys: no mesh named {args.object!r}")
        sys.exit(1)
    key = add_key(obj, args.key, args.offset)
    if args.driver_object:
        holder = bpy.data.objects.get(args.driver_object)
        if holder is None:
            print(f"shape_keys: no object named {args.driver_object!r}")
            sys.exit(1)
        drive(key, holder, args.driver_prop)
        holder[args.driver_prop] = 1.0
        bpy.context.view_layer.update()
        bpy.context.scene.frame_set(bpy.context.scene.frame_current)
        if abs(key.value - 1.0) > 1e-6:
            print(f"shape_keys: the driver didn't set {key.name} (value {key.value})")
            sys.exit(1)
        holder[args.driver_prop] = 0.0
    names = [k.name for k in obj.data.shape_keys.key_blocks]
    print(f"{obj.name}: shape keys {names}")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()
