#!/usr/bin/env python3
"""Check typing through real input methods in aura-desktop's chat input,
end to end, on Linux: X11 (Xvfb) with ibus and fcitx5, and Wayland
(sway headless) with fcitx5, each against the native chat panel and the
grid chat (AURA_DESKTOP_NATIVE_CHAT=0). See README.md next to this file
and docs/desktop-native-chat-ime.md for what is checked and why.

    python3 scripts/ime_check/run.py                 # the whole matrix
    python3 scripts/ime_check/run.py --display x11 --im ibus --chat native
    python3 scripts/ime_check/run.py --install       # apt-get what it needs
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent.parent  # repos/aura-harness
sys.path.insert(0, str(HERE))

from judge import judge  # noqa: E402
from sessions import Plan, Session, SessionError  # noqa: E402
from steps import Driver, Moment, Recording, run_scenario, save  # noqa: E402

PACKAGES = [
    "xvfb", "xdotool", "imagemagick", "python3-pil", "x11-utils", "dbus-x11", "locales",
    "ibus", "ibus-mozc", "ibus-libpinyin", "mozc-server",
    "fcitx5", "fcitx5-mozc", "fcitx5-chinese-addons", "fcitx5-frontend-gtk3", "fcitx5-module-xorg",
    "sway", "weston", "wtype", "grim", "wayland-utils",
    "fonts-noto-cjk", "libxkbcommon-x11-0",
    "tesseract-ocr", "tesseract-ocr-jpn", "tesseract-ocr-chi-sim",
]
TOOLS = ["Xvfb", "xdotool", "import", "dbus-daemon", "ibus-daemon", "fcitx5", "fcitx5-remote",
         "sway", "swaymsg", "wtype", "grim"]

# Every cell of the matrix: (display, input method).
CELLS = [
    ("x11", "ibus"),
    ("x11", "fcitx5"),
    ("x11", "fcitx5-popup"),
    ("sway", "fcitx5"),
]
CHECK_ORDER = [
    "jp_commit", "zh_commit", "cancel", "backspace_in_preedit", "enter_in_preedit", "wide_text",
    "preedit_inline", "cancel_clears", "candidate_near_caret", "candidate_clear_of_text",
    "ime_events", "cursor_rect", "wrap", "long_preedit_inside", "long_preedit_caret", "messages",
]


def install() -> None:
    subprocess.run(["sudo", "apt-get", "install", "-y", "--no-install-recommends", *PACKAGES], check=True)
    gen = Path("/etc/locale.gen")
    if gen.exists() and "\nen_US.UTF-8" not in gen.read_text():
        subprocess.run(["sudo", "sed", "-i", "s/^# *en_US.UTF-8/en_US.UTF-8/", str(gen)], check=True)
        subprocess.run(["sudo", "locale-gen"], check=True)


def missing_tools() -> list[str]:
    return [t for t in TOOLS if shutil.which(t) is None]


def build_app(release: bool) -> Path:
    args = ["cargo", "build", "-p", "aura-desktop"] + (["--release"] if release else [])
    subprocess.run(args, cwd=PROJECT, check=True)
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=PROJECT, check=True, capture_output=True).stdout)
    return Path(meta["target_directory"]) / ("release" if release else "debug") / "aura-desktop"


def build_probe(out: Path) -> Path:
    """The bare winit probe, copied out of the repo and built there, so
    nothing is generated in the source tree."""
    src = out / "winit-probe-src"
    shutil.copytree(HERE / "winit_probe", src, dirs_exist_ok=True)
    target = out.parent / "winit-probe-target"
    subprocess.run(["cargo", "build", "--release", "--manifest-path", str(src / "Cargo.toml"),
                    "--target-dir", str(target)], check=True)
    return target / "release" / "ime-check-winit-probe"


def weston_probe(out: Path) -> dict:
    """Whether headless weston offers what winit needs for input methods
    on Wayland (text-input-v3)."""
    if shutil.which("weston") is None or shutil.which("wayland-info") is None:
        return {"status": "n/a", "detail": "weston or wayland-info is not installed"}
    s = Session(Plan("weston", "none", "none"), out / "weston", Path("/bin/true"))
    try:
        s.start()
        info = s.run(["wayland-info"], timeout=10).stdout.decode()
    except SessionError as error:
        return {"status": "n/a", "detail": f"weston did not start: {error}"}
    finally:
        s.stop()
    names = sorted({line.split("'")[1] for line in info.splitlines()
                    if "interface: '" in line and ("text_input" in line or "input_method" in line)})
    v3 = "zwp_text_input_manager_v3" in names
    return {
        "status": "pass" if v3 else "fail",
        "detail": ("offers " + ", ".join(names)) if names else "offers no text-input or input-method protocol",
        "text_input_v3": v3,
    }


def run_cell(plan: Plan, app: Path, out: Path, probe: Path | None) -> dict:
    root = out / plan.name
    s = Session(plan, root, app)
    record: dict = {"plan": plan.__dict__, "results": {}, "sent": [], "errors": []}
    try:
        s.start()
        s.start_im()
        s.start_app()
        d = Driver(s, root / "shots")
        rec = run_scenario(d)
        save(rec, root / "recording.json")
        record["sent"] = d.sent()
        record["results"] = {k: v.__dict__ for k, v in judge(s, rec, d.sent()).items()}
        record["window"] = s.window
    except (SessionError, subprocess.SubprocessError, OSError) as error:
        record["errors"].append(f"{type(error).__name__}: {error}")
    finally:
        record["dead"] = s.dead()
        s.stop()
    if probe is not None and plan.chat == "native" and not record["errors"]:
        record["winit_probe"] = run_probe(plan, probe, out)
    return record


def run_probe(plan: Plan, probe: Path, out: Path) -> str:
    """The same keys into the bare winit probe; its event log."""
    root = out / f"{plan.name}-winit-probe"
    s = Session(plan, root, probe, probe=True)
    try:
        s.start()
        s.start_im()
        s.start_app()
        d = Driver(s, root / "shots")
        rec = run_scenario(d)
        save(rec, root / "recording.json")
    except (SessionError, subprocess.SubprocessError, OSError) as error:
        return f"probe failed: {error}"
    finally:
        s.stop()
    return str(root / "app.log")


def rejudge(out: Path) -> int:
    """Judge a finished run's recordings again, after a change to the
    checks, without running the sessions again."""
    data = json.loads((out / "results.json").read_text())
    for record in data["cells"]:
        plan = Plan(**record["plan"])
        root = out / plan.name
        if not (root / "recording.json").exists():
            continue
        s = Session(plan, root, Path("/bin/true"))
        s.window = tuple(record.get("window") or (0, 0, 1320, 860))
        rec = Recording([Moment(**m) for m in json.loads((root / "recording.json").read_text())])
        record["results"] = {k: v.__dict__ for k, v in judge(s, rec, record["sent"]).items()}
    (out / "results.json").write_text(json.dumps(data, ensure_ascii=False, indent=1))
    (out / "results.md").write_text(markdown(data["cells"], data["weston"]))
    print(f"results in {out}")
    return 0


def markdown(records: list, weston: dict) -> str:
    cells = [r["plan"] for r in records]
    head = "| Check | " + " | ".join(f"{c['display']} {c['im']} {c['chat']}" for c in cells) + " |"
    lines = [head, "|---|" + "---|" * len(cells)]
    for check in CHECK_ORDER:
        row = []
        for r in records:
            res = r["results"].get(check)
            row.append(res["status"] if res else ("error" if r["errors"] else "-"))
        if any(v != "-" for v in row):
            lines.append(f"| {check} | " + " | ".join(row) + " |")
    lines.append("")
    lines.append(f"weston (headless) text-input-v3: {weston['status']}: {weston['detail']}")
    lines.append("")
    for r in records:
        c = r["plan"]
        lines.append(f"### {c['display']} {c['im']} {c['chat']}")
        lines.append("")
        for e in r["errors"]:
            lines.append(f"- error: {e}")
        lines.append(f"- sent: {json.dumps(r['sent'], ensure_ascii=False)[:300]}")
        for check in CHECK_ORDER:
            res = r["results"].get(check)
            if res:
                lines.append(f"- {check}: **{res['status']}**: {res['detail']}")
        lines.append("")
    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--install", action="store_true", help="apt-get the packages, then exit")
    ap.add_argument("--no-build", action="store_true", help="use the aura-desktop already built")
    ap.add_argument("--debug", action="store_true", help="a debug build instead of release")
    ap.add_argument("--app", type=Path, help="this aura-desktop binary (implies --no-build)")
    ap.add_argument("--display", choices=["x11", "sway"], help="only this display")
    ap.add_argument("--im", choices=["ibus", "fcitx5", "fcitx5-popup"], help="only this input method")
    ap.add_argument("--chat", choices=["native", "grid"], help="only this chat")
    ap.add_argument("--winit-probe", action="store_true",
                    help="also run the keys into a bare winit window and keep its events")
    ap.add_argument("--out", type=Path, help="results folder (default target/ime-check/<time>)")
    ap.add_argument("--rejudge", type=Path, metavar="DIR", help="judge a finished run's recordings again")
    args = ap.parse_args()

    if args.rejudge:
        return rejudge(args.rejudge)

    if args.install:
        install()
        return 0
    missing = missing_tools()
    if missing:
        print(f"missing: {', '.join(missing)}\ninstall with: python3 {Path(__file__).name} --install\n"
              f"or: sudo apt-get install {' '.join(PACKAGES)}", file=sys.stderr)
        return 2
    if args.app:
        app = args.app.resolve()
    elif args.no_build:
        app = PROJECT.parent.parent / "target" / ("debug" if args.debug else "release") / "aura-desktop"
        if not app.exists():
            app = build_app(not args.debug)
    else:
        app = build_app(not args.debug)
    out = args.out or PROJECT.parent.parent / "target" / "ime-check" / time.strftime("%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)
    probe = build_probe(out) if args.winit_probe else None

    records = []
    for display, im in CELLS:
        if (args.display and display != args.display) or (args.im and im != args.im):
            continue
        for chat in ("native", "grid"):
            if args.chat and chat != args.chat:
                continue
            plan = Plan(display, im, chat)
            print(f"== {plan.name}", flush=True)
            record = run_cell(plan, app, out, probe)
            records.append(record)
            for k in CHECK_ORDER:
                if k in record["results"]:
                    print(f"   {k}: {record['results'][k]['status']}", flush=True)
            for e in record["errors"]:
                print(f"   error: {e}", flush=True)
    weston = weston_probe(out) if not (args.display or args.im or args.chat) else {"status": "-", "detail": "not run"}
    (out / "results.json").write_text(json.dumps({"cells": records, "weston": weston}, ensure_ascii=False, indent=1))
    (out / "results.md").write_text(markdown(records, weston))
    print(f"results in {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
