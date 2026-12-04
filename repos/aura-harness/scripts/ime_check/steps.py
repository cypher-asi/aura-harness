"""The scripted scenario every session runs, with its key and screenshot
backends: xdotool (XTEST) and ImageMagick on X11, wtype
(virtual-keyboard-v1) and grim on Wayland. Keys go in through the
display server, so they pass through the real input method.
"""

from __future__ import annotations

import json
import time
from dataclasses import dataclass, field
from pathlib import Path

from sessions import SCREEN, Session

# How long the demo session's scripted turn takes to finish after a
# message is sent (thinking, three tools and a streamed reply), with room.
TURN_SECONDS = 6.0
# How long the window and the input method get to draw after a key.
SETTLE_SECONDS = 0.9

# Typed in Mozc and committed without conversion, ten times per commit
# and five commits: 200 wide characters, enough to wrap at least twice.
WIDE_ROMAJI = "nihongo"
WIDE_KANA = "にほんご"
WIDE_PER_COMMIT = 10
WIDE_COMMITS = 5
LONG_PREEDIT_REPEAT = 6


@dataclass
class Moment:
    """What the run saw at one point of the scenario."""

    label: str
    shot: str
    im_windows: list
    log_offset: int
    sent: int
    note: str = ""
    at_ms: int = 0


@dataclass
class Recording:
    """Everything one session's scenario produced, for the judge."""

    moments: list = field(default_factory=list)
    errors: list = field(default_factory=list)

    def moment(self, label: str) -> Moment | None:
        return next((m for m in self.moments if m.label == label), None)

    def to_json(self) -> list:
        return [m.__dict__ for m in self.moments]


class Driver:
    """Keys in, pixels out, for one session."""

    def __init__(self, session: Session, shots: Path):
        self.s = session
        self.shots = shots
        self.shots.mkdir(parents=True, exist_ok=True)
        self.wayland = session.plan.display != "x11"
        self.recording = Recording()

    # ---- keys ----------------------------------------------------------
    def type(self, text: str) -> None:
        if self.wayland:
            self.s.run(["wtype", "-d", "40", text], timeout=60)
        else:
            self.s.run(["xdotool", "type", "--delay", "60", text], timeout=60)
        time.sleep(SETTLE_SECONDS)

    def key(self, name: str) -> None:
        if self.wayland:
            self.s.run(["wtype", "-k", name])
        else:
            self.s.run(["xdotool", "key", name])
        time.sleep(SETTLE_SECONDS)

    # ---- what is on screen -----------------------------------------------
    def shot(self, label: str, note: str = "") -> Moment:
        path = self.shots / f"{label}.png"
        if self.wayland:
            self.s.run(["grim", str(path)], timeout=20)
        else:
            self.s.run(["import", "-window", "root", str(path)], timeout=20)
        log = self.s.root / "app.log"
        moment = Moment(
            label=label,
            shot=str(path),
            im_windows=self.im_windows(),
            log_offset=log.stat().st_size if log.exists() else 0,
            sent=len(self.sent()),
            note=note,
            at_ms=int(time.time() * 1000),
        )
        self.recording.moments.append(moment)
        return moment

    def im_windows(self) -> list:
        """The input method's windows shown on X11 (candidates,
        predictions, its own preedit): every visible top-level window but
        the root and the app, as [x, y, width, height]."""
        if self.wayland:
            return []
        out = self.s.run(["xdotool", "search", "--onlyvisible", "--name", ""]).stdout.split()
        app = self.s.env.get("AURA_WINDOW")
        found = []
        for wid in (w.decode() for w in out):
            if wid == app:
                continue
            geo = self.s.run(["xdotool", "getwindowgeometry", "--shell", wid]).stdout.decode()
            vals = dict(line.split("=", 1) for line in geo.split() if "=" in line)
            try:
                rect = [int(vals[k]) for k in ("X", "Y", "WIDTH", "HEIGHT")]
            except (KeyError, ValueError):
                continue
            if rect[2] * rect[3] < 400 or (rect[2], rect[3]) == SCREEN:
                continue
            found.append(rect)
        return found

    def sent(self) -> list[str]:
        """The messages the demo session received, in order."""
        path = self.s.transcript
        if path is None or not path.exists():
            return []
        parts = path.read_text(encoding="utf-8").split("\x1e")
        return parts[:-1]

    def send(self) -> None:
        self.key("Return")
        time.sleep(TURN_SECONDS)


def run_scenario(d: Driver) -> Recording:
    """The scenario of `docs/desktop-native-chat-ime.md`, section 2."""
    s = d.s
    d.shot("empty", "the input before anything is typed")

    # 1. Japanese: compose, convert, open the candidates, commit.
    s.engine("ja")
    d.type("nihon")
    d.shot("jp_preedit", "Mozc composing にほん: inline preedit")
    d.key("space")
    d.shot("jp_converted", "first Space: converted to 日本")
    d.key("space")
    d.shot("jp_candidates", "second Space: the candidate list, its second entry chosen")
    d.key("Up")
    d.key("Return")
    d.shot("jp_commit", "Up back to 日本, Enter commits it")

    # 2. Chinese: compose and commit the first candidate.
    s.engine("zh")
    d.type("zhongwen")
    d.shot("zh_preedit", "Pinyin composing zhongwen, with its candidates")
    d.key("space")
    d.shot("zh_commit", "Space commits 中文")

    # 3. Cancel a composition, then send: 日本中文 and nothing else.
    s.engine("ja")
    d.type("kana")
    d.shot("cancel_preedit", "Mozc composing かな")
    d.key("Escape")
    d.shot("cancel_after", "Escape cancels it: the input is as before")
    d.send()
    d.shot("sent_1", "Enter sent the first message")

    # 4. Backspace and Enter in the middle of a composition.
    d.type("nihon")
    d.key("BackSpace")
    d.shot("bs_preedit", "Backspace inside the composition: にほ")
    d.key("Return")
    d.shot("enter_commit", "Enter inside the composition commits it and sends nothing")
    d.send()
    d.shot("sent_2", "a second Enter sends にほ")

    # 5. A long line of wide characters, then a long composition at its end.
    for _ in range(WIDE_COMMITS):
        d.type(WIDE_ROMAJI * WIDE_PER_COMMIT)
        d.key("Return")
    d.shot("wrap", f"{WIDE_COMMITS * WIDE_PER_COMMIT * len(WIDE_KANA)} wide characters committed")
    d.type(WIDE_ROMAJI * LONG_PREEDIT_REPEAT)
    d.shot("long_preedit", "a long composition at the end of the wrapped text")
    d.key("Escape")
    d.shot("long_cancel", "Escape cancels the long composition")
    d.send()
    d.shot("sent_3", "Enter sends the long line")
    return d.recording


def expected_messages() -> list[str]:
    """What the session should have been sent, message by message."""
    return ["日本中文", "にほ", WIDE_KANA * WIDE_PER_COMMIT * WIDE_COMMITS]


def save(recording: Recording, path: Path) -> None:
    path.write_text(json.dumps(recording.to_json(), ensure_ascii=False, indent=1))
