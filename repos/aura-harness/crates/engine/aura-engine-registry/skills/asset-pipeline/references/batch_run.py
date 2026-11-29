"""Run a Blender script over every .blend file under a folder, one headless
Blender per file. Plain Python 3.9+, no bpy. Tested with Blender 4.2.9 LTS and 4.5 LTS.

    python3 batch_run.py --blender blender --script validate_scene.py --root art/source \
        [--jobs 2] [--log-dir /tmp/logs] [-- script args...]

Exits 1 when any file failed.
"""
import argparse
import concurrent.futures
import pathlib
import subprocess
import sys


def parse_args():
    argv = sys.argv[1:]
    passed = argv[argv.index("--") + 1:] if "--" in argv else []
    argv = argv[: argv.index("--")] if "--" in argv else argv
    parser = argparse.ArgumentParser(prog="batch_run")
    parser.add_argument("--blender", default="blender")
    parser.add_argument("--script", required=True)
    parser.add_argument("--root", required=True)
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--log-dir")
    parser.add_argument("--timeout", type=int, default=1800, help="seconds per file")
    args = parser.parse_args(argv)
    args.script_args = passed
    return args


def run(args, blend):
    command = [args.blender, "-b", str(blend), "--factory-startup", "--python-exit-code", "1",
               "--python", args.script, "--", *args.script_args]
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=args.timeout)
        code, output = done.returncode, done.stdout + done.stderr
    except subprocess.TimeoutExpired:
        code, output = -1, f"timed out after {args.timeout}s"
    if args.log_dir:
        log = pathlib.Path(args.log_dir) / f"{blend.stem}.log"
        log.parent.mkdir(parents=True, exist_ok=True)
        log.write_text(output, encoding="utf-8")
    first_error = next((line for line in output.splitlines() if "Error" in line or "ERROR" in line), "")
    return blend, code, first_error


def main():
    args = parse_args()
    files = sorted(pathlib.Path(args.root).rglob("*.blend"))
    if not files:
        print(f"batch_run: no .blend files under {args.root}")
        sys.exit(1)
    failed = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        for blend, code, first_error in pool.map(lambda f: run(args, f), files):
            ok = code == 0
            failed += not ok
            print(f"{'ok  ' if ok else 'FAIL'} {blend}" + ("" if ok else f" (exit {code}) {first_error}"))
    print(f"batch_run: {len(files)} file(s), {len(files) - failed} ok, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
