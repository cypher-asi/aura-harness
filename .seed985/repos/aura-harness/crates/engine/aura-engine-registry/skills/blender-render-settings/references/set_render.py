"""Set the render engine and quality, and optionally render one frame.
Tested on Blender 4.2.9 LTS and 4.5 LTS: Cycles on the CPU, and setting EEVEE.
Untested here: rendering on a GPU, and rendering with EEVEE, which needs a
GPU or an EGL/OpenGL context (a server without one aborts; use Cycles).

    blender -b scene.blend --python set_render.py -- --engine cycles|eevee [--samples 128]
        [--gpu] [--res 1920 1080] [--percent 100] [--format PNG] [--out /tmp/frame.png] [--render] [--save]
"""
import argparse
import sys

import bpy


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="set_render")
    parser.add_argument("--engine", choices=["cycles", "eevee"], default="cycles")
    parser.add_argument("--samples", type=int, default=128)
    parser.add_argument("--gpu", action="store_true")
    parser.add_argument("--res", type=int, nargs=2, default=(1920, 1080))
    parser.add_argument("--percent", type=int, default=100)
    parser.add_argument("--format", default="PNG")
    parser.add_argument("--out")
    parser.add_argument("--render", action="store_true")
    parser.add_argument("--save", action="store_true")
    return parser.parse_args(argv)


def eevee_id():
    """The EEVEE engine's id in this Blender: it changed in 4.2 and back in 5.0."""
    for engine in ("BLENDER_EEVEE_NEXT", "BLENDER_EEVEE"):
        try:
            bpy.context.scene.render.engine = engine
            return engine
        except TypeError:
            continue
    raise RuntimeError("no EEVEE engine in this Blender")


def use_gpu(scene):
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA", "HIP", "METAL", "ONEAPI"):
        try:
            prefs.compute_device_type = kind
        except TypeError:
            continue
        prefs.get_devices()
        gpus = [d for d in prefs.devices if d.type == kind]
        if gpus:
            for device in prefs.devices:
                device.use = device.type == kind
            scene.cycles.device = "GPU"
            return f"{kind}: {[d.name for d in gpus]}"
    scene.cycles.device = "CPU"
    return "no GPU found, CPU"


def main():
    args = parse_args()
    scene = bpy.context.scene
    if args.engine == "cycles":
        scene.render.engine = "CYCLES"
        scene.cycles.samples = args.samples
        scene.cycles.use_adaptive_sampling = True
        scene.cycles.use_denoising = True
        device = use_gpu(scene) if args.gpu else "CPU"
    else:
        eevee_id()
        scene.eevee.taa_render_samples = args.samples
        device = "GPU (EEVEE)"
    scene.render.resolution_x, scene.render.resolution_y = args.res
    scene.render.resolution_percentage = args.percent
    scene.render.image_settings.file_format = args.format
    if args.out:
        scene.render.filepath = args.out
    print(f"render: {scene.render.engine}, {args.samples} samples, {device}, "
          f"{args.res[0]}x{args.res[1]} at {args.percent}%, {args.format}")
    if args.render:
        bpy.ops.render.render(write_still=True)
        print(f"rendered {bpy.path.abspath(scene.render.filepath)}")
    if args.save:
        bpy.ops.wm.save_mainfile()


if __name__ == "__main__":
    main()
