"""Start and stop what one run of the IME check needs: a display server
(Xvfb, or sway or weston headless), a session D-Bus, an input method
framework (ibus or fcitx5) and `aura-desktop --demo`.

Everything runs in a throwaway HOME and XDG_RUNTIME_DIR under the run's
folder, so the user's own input method settings are never read or
written.
"""

from __future__ import annotations

import os
import shutil
import signal
import subprocess
import time
from dataclasses import dataclass, field
from pathlib import Path

# The X11 screen; IME_CHECK_SCREEN=WxH changes it, for instance to
# leave the input method little room under the input.
SCREEN = tuple(int(n) for n in os.environ.get("IME_CHECK_SCREEN", "1600x1000").split("x"))
LOCALE = "en_US.UTF-8"

# Mozc starts in direct (Latin) input under ibus unless told otherwise.
# The rest is ibus-mozc's default file.
MOZC_IBUS = """engines {
  name : "mozc-jp"
  longname : "Mozc"
  layout : "default"
  layout_variant : ""
  layout_option : ""
  rank : 80
}
active_on_launch: True
"""

FCITX_PROFILE = """[Groups/0]
Name=Default
Default Layout=us
DefaultIM=mozc

[Groups/0/Items/0]
Name=keyboard-us
Layout=

[Groups/0/Items/1]
Name=mozc
Layout=

[Groups/0/Items/2]
Name=pinyin
Layout=

[GroupOrder]
0=Default
"""

# Keep fcitx5 from asking anything or starting things a headless run
# can't show.
FCITX_CONFIG = """[Behavior]
ShareInputState=All
ShowInputMethodInformation=False
ShowFirstInputMethodInformation=False
"""

SWAY_CONFIG = """output HEADLESS-1 resolution {w}x{h} position 0 0 bg #202020 solid_color
default_border none
default_floating_border none
focus_follows_mouse no
for_window [title="AURA"] floating enable, move position 0 0
for_window [title="IME-PROBE"] floating enable, move position 0 0
seat * hide_cursor 1
"""


class SessionError(RuntimeError):
    """A part of the session would not start."""


@dataclass
class Plan:
    """One cell of the matrix."""

    display: str  # x11, sway or weston (probe only)
    # ibus; fcitx5 with XIM's on-the-spot style on X11, so the app draws
    # the preedit; or fcitx5-popup, fcitx5's X11 default, which draws the
    # preedit in its own window and sends the app only commits
    im: str
    chat: str  # native or grid

    @property
    def name(self) -> str:
        return f"{self.display}-{self.im}-{self.chat}"


@dataclass
class Session:
    """A running display, bus, input method and app, with the environment
    every helper command needs to reach them."""

    plan: Plan
    root: Path
    app: Path
    env: dict = field(default_factory=dict)
    procs: list = field(default_factory=list)
    log: list = field(default_factory=list)
    window: tuple | None = None  # x, y, width, height of the app window
    transcript: Path | None = None
    # Run the bare winit probe (winit_probe/) in place of the app.
    probe: bool = False

    @property
    def title(self) -> str:
        return "IME-PROBE" if self.probe else "AURA"

    # ---- setup -------------------------------------------------------
    def start(self) -> "Session":
        self.root.mkdir(parents=True, exist_ok=True)
        home = self.root / "home"
        runtime = self.root / "run"
        for d in (home, runtime):
            d.mkdir(parents=True, exist_ok=True)
        runtime.chmod(0o700)
        self.env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(home),
            "XDG_RUNTIME_DIR": str(runtime),
            "XDG_CONFIG_HOME": str(home / ".config"),
            "XDG_DATA_HOME": str(home / ".local/share"),
            "XDG_CACHE_HOME": str(home / ".cache"),
            "LANG": LOCALE,
            "LC_ALL": LOCALE,
            "NO_AT_BRIDGE": "1",
        }
        self._write_im_config(home)
        if self.plan.display == "x11":
            self._start_xvfb()
        elif self.plan.display == "sway":
            self._start_sway()
        else:
            self._start_weston()
        self._start_bus()
        return self

    def _spawn(self, name: str, argv: list[str], env: dict | None = None) -> subprocess.Popen:
        out = open(self.root / f"{name}.log", "wb")
        proc = subprocess.Popen(
            argv,
            env=env or self.env,
            stdout=out,
            stderr=subprocess.STDOUT,
            stdin=subprocess.DEVNULL,
            cwd=self.root,
            start_new_session=True,
        )
        self.procs.append((name, proc))
        return proc

    def run(self, argv: list[str], timeout: float = 10, check: bool = False) -> subprocess.CompletedProcess:
        """Run a helper command in the session's environment."""
        result = subprocess.run(
            argv,
            env=self.env,
            capture_output=True,
            timeout=timeout,
            cwd=self.root,
        )
        if check and result.returncode != 0:
            raise SessionError(f"{argv[0]} failed: {result.stderr.decode(errors='replace')}")
        return result

    def _wait(self, what: str, ready, timeout: float = 20) -> None:
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if ready():
                return
            for name, proc in self.procs:
                if proc.poll() is not None:
                    raise SessionError(f"{name} exited while waiting for {what}; see {name}.log")
            time.sleep(0.2)
        raise SessionError(f"timed out waiting for {what}")

    def _start_xvfb(self) -> None:
        number = 90 + os.getpid() % 100
        while Path(f"/tmp/.X11-unix/X{number}").exists():
            number += 1
        w, h = SCREEN
        self._spawn("xvfb", ["Xvfb", f":{number}", "-screen", "0", f"{w}x{h}x24", "-nolisten", "tcp"])
        self.env["DISPLAY"] = f":{number}"
        self._wait("Xvfb", lambda: Path(f"/tmp/.X11-unix/X{number}").exists())

    def _wayland_socket(self) -> str | None:
        runtime = Path(self.env["XDG_RUNTIME_DIR"])
        for sock in sorted(runtime.glob("wayland-*")):
            if not sock.name.endswith(".lock"):
                return sock.name
        return None

    def _start_sway(self) -> None:
        config = self.root / "sway.conf"
        w, h = SCREEN
        config.write_text(SWAY_CONFIG.format(w=w, h=h))
        env = dict(
            self.env,
            WLR_BACKENDS="headless",
            WLR_RENDERER="pixman",
            WLR_LIBINPUT_NO_DEVICES="1",
            WLR_HEADLESS_OUTPUTS="1",
        )
        self._spawn("sway", ["sway", "--unsupported-gpu", "-c", str(config)], env)
        self._wait("sway's socket", lambda: self._wayland_socket() is not None)
        self.env["WAYLAND_DISPLAY"] = self._wayland_socket()
        runtime = Path(self.env["XDG_RUNTIME_DIR"])
        self._wait("sway's IPC", lambda: any(runtime.glob("sway-ipc.*.sock")))
        self.env["SWAYSOCK"] = str(next(runtime.glob("sway-ipc.*.sock")))

    def _start_weston(self) -> None:
        w, h = SCREEN
        self._spawn(
            "weston",
            ["weston", "--backend=headless", f"--width={w}", f"--height={h}", "--socket=wayland-9", "--idle-time=0"],
        )
        self._wait("weston's socket", lambda: self._wayland_socket() is not None)
        self.env["WAYLAND_DISPLAY"] = self._wayland_socket()

    def _start_bus(self) -> None:
        address = f"unix:path={self.root / 'bus'}"
        self._spawn(
            "dbus",
            ["dbus-daemon", "--session", "--nofork", "--nopidfile", f"--address={address}"],
        )
        self.env["DBUS_SESSION_BUS_ADDRESS"] = address
        self._wait("the session bus", lambda: (self.root / "bus").exists())

    def _write_im_config(self, home: Path) -> None:
        mozc = home / ".config/mozc"
        mozc.mkdir(parents=True, exist_ok=True)
        (mozc / "ibus_config.textproto").write_text(MOZC_IBUS)
        fcitx = home / ".config/fcitx5"
        fcitx.mkdir(parents=True, exist_ok=True)
        (fcitx / "profile").write_text(FCITX_PROFILE)
        (fcitx / "config").write_text(FCITX_CONFIG)
        if self.plan.im == "fcitx5":
            (fcitx / "conf").mkdir(exist_ok=True)
            (fcitx / "conf/xim.conf").write_text("UseOnTheSpot=True\n")

    # ---- input method --------------------------------------------------
    def start_im(self) -> None:
        if self.plan.im == "ibus":
            self.env["XMODIFIERS"] = "@im=ibus"
            self.env["GTK_IM_MODULE"] = "ibus"
            self._spawn("ibus", ["ibus-daemon", "--xim", "--replace", "--verbose"])
            self._wait("ibus", lambda: self.run(["ibus", "address"]).returncode == 0
                       and self.run(["ibus", "engine"]).returncode == 0, timeout=30)
        else:
            self.env["XMODIFIERS"] = "@im=fcitx"
            self.env["GTK_IM_MODULE"] = "fcitx"
            self._spawn("fcitx5", ["fcitx5", "--replace"])
            self._wait("fcitx5", lambda: self.run(["fcitx5-remote"]).returncode == 0
                       and self.run(["fcitx5-remote"]).stdout.strip() != b"", timeout=30)
        time.sleep(1.5)

    def engine(self, name: str) -> None:
        """Switch to an input method engine: `ja` (Mozc) or `zh` (Pinyin)."""
        if self.plan.im == "ibus":
            engine = {"ja": "mozc-jp", "zh": "libpinyin"}[name]
            # ibus refuses a global engine until its panel is up.
            for _ in range(30):
                # `ibus engine NAME` can exit 1 having switched.
                self.run(["ibus", "engine", engine])
                if self.engine_now() == engine:
                    break
                time.sleep(0.5)
            else:
                raise SessionError(f"ibus would not switch to {engine}")
        else:
            engine = {"ja": "mozc", "zh": "pinyin"}[name]
            self.run(["fcitx5-remote", "-s", engine], check=True)
            self.run(["fcitx5-remote", "-o"])
        time.sleep(0.6)

    def engine_now(self) -> str:
        if self.plan.im == "ibus":
            return self.run(["ibus", "engine"]).stdout.decode().strip()
        return self.run(["fcitx5-remote", "-n"]).stdout.decode().strip()

    # ---- the app ---------------------------------------------------------
    def start_app(self) -> None:
        self.transcript = self.root / "transcript.txt"
        env = dict(
            self.env,
            AURA_DESKTOP_RENDERER="cpu",
            AURA_DESKTOP_DEMO_TRANSCRIPT=str(self.transcript),
            AURA_DESKTOP_NATIVE_CHAT="1" if self.plan.chat == "native" else "0",
            AURA_HOME=str(Path(self.env["HOME"]) / ".aura"),
            RUST_LOG=os.environ.get("IME_CHECK_RUST_LOG", "aura_desktop=info,winit=info"),
        )
        if self.plan.display == "x11":
            env.pop("WAYLAND_DISPLAY", None)
        else:
            env.pop("DISPLAY", None)
            # The client's side of the protocol: what text-input-v3 says
            # to the app and the cursor rectangle the app sends back.
            env["WAYLAND_DEBUG"] = "client"
        workdir = self.root / "workspace"
        workdir.mkdir(exist_ok=True)
        argv = [str(self.app)] if self.probe else [str(self.app), "--demo", "--workspace", str(workdir)]
        self._spawn("app", argv, env)
        if self.plan.display == "x11":
            self._find_x11_window()
        else:
            self._find_sway_window()
        time.sleep(3)

    def _find_x11_window(self) -> None:
        found = {}

        def ready() -> bool:
            out = self.run(["xdotool", "search", "--onlyvisible", "--name", f"^{self.title}$"]).stdout.split()
            if out:
                found["id"] = out[-1].decode()
            return bool(out)

        self._wait("the app's window", ready, timeout=60)
        wid = found["id"]
        geo = self.run(["xdotool", "getwindowgeometry", "--shell", wid]).stdout.decode()
        vals = dict(line.split("=", 1) for line in geo.split() if "=" in line)
        self.window = (int(vals["X"]), int(vals["Y"]), int(vals["WIDTH"]), int(vals["HEIGHT"]))
        self.env["AURA_WINDOW"] = wid
        self.run(["xdotool", "windowfocus", "--sync", wid])

    def _find_sway_window(self) -> None:
        import json

        found = {}

        def ready() -> bool:
            out = self.run(["swaymsg", "-t", "get_tree", "-r"]).stdout
            try:
                tree = json.loads(out)
            except ValueError:
                return False
            stack = [tree]
            while stack:
                node = stack.pop()
                if node.get("name") == self.title and node.get("pid"):
                    found["rect"] = node["rect"]
                    return True
                stack.extend(node.get("nodes", []) + node.get("floating_nodes", []))
            return False

        self._wait("the app's window", ready, timeout=60)
        r = found["rect"]
        self.window = (r["x"], r["y"], r["width"], r["height"])
        self.run(["swaymsg", f'[title="{self.title}"]', "focus"])

    def alive(self) -> bool:
        return all(proc.poll() is None for _, proc in self.procs)

    def dead(self) -> list[str]:
        return [name for name, proc in self.procs if proc.poll() is not None]

    # ---- teardown --------------------------------------------------------
    def stop(self) -> None:
        for _, proc in reversed(self.procs):
            if proc.poll() is None:
                try:
                    os.killpg(proc.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
        for _, proc in reversed(self.procs):
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
        self._kill_leftovers()
        home = Path(self.env.get("HOME", self.root / "home"))
        shutil.rmtree(home / ".cache", ignore_errors=True)

    def _kill_leftovers(self) -> None:
        """Input method helpers that left the session's process groups
        (mozc_server daemonizes): anything still running with the
        session's HOME."""
        home = f"HOME={self.env.get('HOME', '')}".encode()
        for proc in Path("/proc").iterdir():
            if not proc.name.isdigit():
                continue
            try:
                environ = (proc / "environ").read_bytes().split(b"\0")
            except OSError:
                continue
            if home in environ:
                try:
                    os.kill(int(proc.name), signal.SIGKILL)
                except ProcessLookupError:
                    pass
