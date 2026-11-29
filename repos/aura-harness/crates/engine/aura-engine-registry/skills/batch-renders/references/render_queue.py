"""Render .blend files, or chunks of a frame range, one Blender process each.
Plain Python 3.9+, no bpy. Tested with Blender 4.2.9 LTS and 4.5 LTS (Cycles, CPU).

    python3 render_queue.py --blender blender --out /renders/{stem}/frame_#### [--format PNG]
        [--frames 1-240 --chunk 60] [--engine CYCLES] [--device CPU] [--dry-run] shot.blend ...

{stem} in --out is each file's name without .blend. Without --frames each
file renders its own frame range. Exits 1 when any job failed.
"""
import argparse
import pathlib
import subprocess
import sys


def parse_args():
    parser = argparse.ArgumentParser(prog="render_queue")
    parser.add_argument("files", nargs="+")
    parser.add_argument("--blender", default="blender")
    parser.add_argument("--out", required=True)
    parser.add_argument("--format", default="PNG")
    parser.add_argument("--frames", help="first-last, for example 1-240")
    parser.add_argument("--chunk", type=int, default=0, help="frames per job (0: one job)")
    parser.add_argument("--engine", help="CYCLES, or the EEVEE id of this Blender")
    parser.add_argument("--device", help="Cycles device: CPU, CUDA, OPTIX, HIP, ONEAPI, METAL")
    parser.add_argument("--dry-run", action="store_true", help="print the commands only")
    return parser.parse_args()


def chunks(frames, size):
    if not frames:
        return [None]
    first, last = (int(n) for n in frames.split("-"))
    size = size or last - first + 1
    return [(start, min(start + size - 1, last)) for start in range(first, last + 1, size)]


def command(args, blend, span):
    cmd = [args.blender, "-b", str(blend), "-o", args.out.format(stem=blend.stem), "-F", args.format]
    if args.engine:
        cmd += ["-E", args.engine]
    if span:
        cmd += ["-s", str(span[0]), "-e", str(span[1])]
    cmd.append("-a")
    if args.device:
        cmd += ["--", "--cycles-device", args.device]
    return cmd


def main():
    args = parse_args()
    jobs = [(pathlib.Path(f), span) for f in args.files for span in chunks(args.frames, args.chunk)]
    failed = 0
    for blend, span in jobs:
        cmd = command(args, blend, span)
        label = f"{blend.name}" + (f" {span[0]}-{span[1]}" if span else "")
        if args.dry_run:
            print(" ".join(cmd))
            continue
        done = subprocess.run(cmd, capture_output=True, text=True)
        saved = sum(1 for line in done.stdout.splitlines() if line.strip().startswith("Saved:"))
        ok = done.returncode == 0 and saved > 0
        failed += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {label}: {saved} frame(s) saved" + ("" if ok else f", exit {done.returncode}"))
    if not args.dry_run:
        print(f"render_queue: {len(jobs)} job(s), {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
