"""Pass or fail for each check of one session, from what the session was
sent (the demo transcript), the screenshots, the input method's windows
on X11 and, on Wayland, the app's side of text-input-v3
(`WAYLAND_DEBUG=client`).

No check needs anyone to look at a screenshot. OCR (tesseract) only
adds a hint to the report: it never decides a result.
"""

from __future__ import annotations

import re
import shutil
import subprocess
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

from PIL import Image, ImageOps

from steps import Recording, expected_messages

# Which frame each composing moment is compared with: the one just
# before the composition started.
COMPOSING = {
    "jp_preedit": "empty",
    "jp_converted": "empty",
    "zh_preedit": "jp_commit",
    "cancel_preedit": "zh_commit",
    "bs_preedit": "sent_1",
    "long_preedit": "wrap",
}


@dataclass
class Result:
    status: str  # pass, fail or n/a
    detail: str


def luma(c) -> int:
    return (c[0] * 3 + c[1] * 6 + c[2]) // 10


@dataclass
class Box:
    x0: int
    y0: int
    x1: int
    y1: int

    def inner(self):
        return (self.x0 + 3, self.y0 + 2, self.x1 - 3, self.y1 - 1)


def find_box(img: Image.Image, window, windows=()) -> Box | None:
    """The input box: the lowest pair of long, even horizontal lines in
    the window's lower half. The input method's `windows` break lines,
    so their own borders aren't taken for the box's."""
    px = img.load()
    wx, wy, ww, wh = window
    bottom = None
    for y in range(wy + wh - 1, wy + wh // 2, -1):
        run = longest_run(px, y, wx, wx + ww, windows)
        if run and run[1] - run[0] >= 300:
            if bottom is None:
                bottom = (y, run)
            elif bottom[0] - y > 12 and abs(run[0] - bottom[1][0]) < 8 and run[2] == bottom[1][2]:
                return Box(run[0], y, run[1], bottom[0])
    return None


def longest_run(px, y, x0, x1, windows=()):
    """The longest run of one non-background color on row `y`, as
    (start, end, color), pixels under `windows` breaking runs."""
    best = None
    start = x0
    prev = None if covered(x0, y, windows) else px[x0, y]
    for x in range(x0 + 1, x1 + 1):
        c = px[x, y] if x < x1 and not covered(x, y, windows) else None
        if c != prev:
            if prev is not None and (best is None or x - start > best[1] - best[0]):
                best = (start, x - 1, prev)
            start, prev = x, c
    if best and luma(best[2]) < 40:
        # A dark run is the background, not a line.
        return None
    return best


def background(img, box: Box, windows=()):
    """The box's most common color, outside the input method's windows."""
    px = img.load()
    x0, y0, x1, y1 = box.inner()
    counts = Counter(
        px[x, y] for y in range(y0, y1, 2) for x in range(x0, x1, 3) if not covered(x, y, windows)
    )
    # A box all under a window: its corner, which is as good as any.
    return counts.most_common(1)[0][0] if counts else px[x0, y0]


def text_rows(img, box: Box):
    """Bands of rows inside the box holding bright (text) pixels."""
    px = img.load()
    bg = luma(background(img, box))
    x0, y0, x1, y1 = box.inner()
    rows = [y for y in range(y0, y1) if any(luma(px[x, y]) > bg + 70 for x in range(x0, x1))]
    bands = []
    for y in rows:
        if bands and y - bands[-1][1] <= 2:
            bands[-1][1] = y
        else:
            bands.append([y, y])
    return [b for b in bands if b[1] - b[0] >= 5]


def text_right(img, box: Box) -> int:
    px = img.load()
    bg = luma(background(img, box))
    x0, y0, x1, y1 = box.inner()
    xs = [x for x in range(x0, box.x1 + 1) for y in range(y0, y1) if luma(px[x, y]) > bg + 70]
    return max(xs) if xs else x0


def covered(x, y, windows) -> bool:
    return any(wx <= x < wx + ww and wy <= y < wy + wh for wx, wy, ww, wh in windows)


def chip(img, ref, box: Box, windows):
    """The preedit's shade: among the pixels inside the box that changed
    since `ref`, outside the input method's windows, the most common
    color, when it is a dim one (a shade, not glyphs). Its extent as
    (x0, y0, x1, y1), or None."""
    a, b = img.load(), ref.load()
    bg_color = background(img, box, windows)
    bg = luma(bg_color)
    x0, y0, x1, y1 = box.inner()
    changed = Counter()
    where = {}
    for y in range(y0, y1):
        for x in range(x0, box.x1 + 1):
            c = a[x, y]
            # A pixel turned background is what the composition hid
            # (the placeholder), not what it drew.
            if c != b[x, y] and c != bg_color and not covered(x, y, windows):
                changed[c] += 1
                lo = where.setdefault(c, [x, y, x, y])
                lo[0], lo[1] = min(lo[0], x), min(lo[1], y)
                lo[2], lo[3] = max(lo[2], x), max(lo[3], y)
    if not changed:
        return None
    color, count = changed.most_common(1)[0]
    if count < 60 or not (0 < abs(luma(color) - bg) < 30):
        return None
    return tuple(where[color])


def row_hidden(windows, box: Box) -> bool:
    """Whether an input method window covers the middle of the input's
    last text row, where the caret is."""
    y = box.y1 - 10
    return any(wy <= y < wy + wh and wx < box.x1 and wx + ww > box.x0 for wx, wy, ww, wh in windows)


def same_input(img, ref, box: Box, windows=()) -> tuple:
    """How many pixels of the box differ, the caret's columns aside, and
    where."""
    a, b = img.load(), ref.load()
    x0, y0, x1, y1 = box.inner()
    cols = Counter()
    for y in range(y0, y1):
        for x in range(x0, x1):
            if a[x, y] != b[x, y] and not covered(x, y, windows):
                cols[x] += 1
    caret = {x for x, n in cols.items() if n >= 8}
    if len(caret) > 3:
        caret = set()
    rest = [x for x in cols if x not in caret]
    span = (min(rest), max(rest)) if rest else None
    return sum(cols[x] for x in rest), span


def ocr(img, rect) -> str:
    """Advisory: what tesseract reads in `rect` (Japanese and Chinese)."""
    if not shutil.which("tesseract") or rect is None:
        return ""
    x0, y0, x1, y1 = rect
    crop = ImageOps.invert(img.convert("L").crop((x0 - 4, y0 - 4, x1 + 4, y1 + 4)))
    crop = crop.resize((crop.width * 4, crop.height * 4), Image.LANCZOS)
    crop = ImageOps.expand(crop, 40, fill=255)
    tmp = Path("/tmp/ime_check_ocr.png")
    crop.save(tmp)
    out = subprocess.run(
        ["tesseract", str(tmp), "-", "-l", "jpn+chi_sim", "--psm", "7"],
        capture_output=True,
        text=True,
    ).stdout
    return " ".join(out.split())


# ---- text-input-v3, as the app saw it --------------------------------------
PROTO = re.compile(r"zwp_text_input_v3@\d+\.(\w+)\((.*)\)")


def protocol(log: Path, start: int, end: int) -> list:
    if not log.exists():
        return []
    with open(log, "rb") as f:
        f.seek(start)
        chunk = f.read(max(0, end - start)).decode(errors="replace")
    out = []
    for line in chunk.splitlines():
        m = PROTO.search(line)
        if m:
            out.append((("->" in line.split("zwp")[0]), m.group(1), m.group(2)))
    return out


def judge(session, rec: Recording, sent: list[str]) -> dict:
    """Every check's result for one session."""
    results: dict[str, Result] = {}
    want = expected_messages()
    results.update(text_checks(rec, sent, want))
    frames = {m.label: Image.open(m.shot).convert("RGB") for m in rec.moments}
    window = session.window or (0, 0, 1320, 860)
    box = find_box(frames["empty"], window) if "empty" in frames else None
    if box is None:
        results["pixels"] = Result("n/a", "the input box was not found in the first frame")
        return results
    results.update(preedit_checks(rec, frames, box, window))
    if session.plan.im == "fcitx5-popup":
        # In its default XIM style fcitx5 draws the composition in its own
        # window and tells the app nothing of it, so there is none to see.
        why = "fcitx5 draws the composition in its own window in this style"
        for check in ("preedit_inline", "long_preedit_inside"):
            results[check] = Result("n/a", f"{why}; {results[check].detail}")
    results.update(wrap_checks(rec, frames, window))
    if session.plan.display == "x11":
        results.update(candidate_checks_x11(rec, frames, box, window))
    else:
        results.update(candidate_checks_wayland(session, rec, frames, box, window))
    if session.plan.im == "fcitx5-popup" and session.plan.chat == "native":
        # This style sends the app no preedit at all: fcitx5 draws it in
        # its own window, so there is nothing inline for the app to draw.
        for name in ("preedit_inline", "long_preedit_inside"):
            if name in results and results[name].status == "fail":
                results[name] = Result("n/a", "fcitx5 draws the preedit in its own window; " + results[name].detail)
    return results


def step_text(rec, sent, before: str, after: str) -> str:
    """What was sent between two moments of the scenario."""
    a, b = rec.moment(before), rec.moment(after)
    if a is None or b is None:
        return ""
    return "".join(sent[a.sent:b.sent])


def shown(text: str) -> str:
    return repr(text if len(text) < 40 else text[:20] + "…" + text[-8:])


def text_checks(rec, sent, want) -> dict:
    r = {}
    first = step_text(rec, sent, "cancel_after", "sent_1")
    second = step_text(rec, sent, "enter_commit", "sent_2")
    third = step_text(rec, sent, "long_cancel", "sent_3")
    # Commits are judged on everything sent, so a later send that took
    # them along still counts; `cancel` holds step 3 to its own message.
    everything = "".join(sent)
    r["jp_commit"] = Result(
        "pass" if everything.startswith("日本") else "fail", f"everything sent starts {shown(everything[:12])}"
    )
    r["zh_commit"] = Result(
        "pass" if everything.startswith("日本中文") else "fail", f"everything sent starts {shown(everything[:12])}"
    )
    r["cancel"] = Result(
        "pass" if first == want[0] else "fail",
        f"step 3 sent {shown(first)}, want {want[0]!r}",
    )
    r["backspace_in_preedit"] = Result(
        "pass" if second.endswith(want[1]) and not second.endswith("にほん") else "fail",
        f"step 4 sent {shown(second)}, want it to end in {want[1]!r}",
    )
    bs, enter = rec.moment("bs_preedit"), rec.moment("enter_commit")
    held = bs is not None and enter is not None and enter.sent == bs.sent
    r["enter_in_preedit"] = Result(
        "pass" if held and second.endswith(want[1]) else "fail",
        f"messages sent before/after the Enter inside the composition: "
        f"{bs.sent if bs else '?'}/{enter.sent if enter else '?'}; then sent {shown(second)}",
    )
    r["wide_text"] = Result(
        "pass" if third == want[2] else "fail",
        f"step 5 sent {len(third)} characters ({shown(third)}), want {len(want[2])}",
    )
    r["messages"] = Result(
        "pass" if sent == want else "fail",
        f"{len(sent)} messages sent, want {len(want)}: {', '.join(shown(m) for m in sent)}",
    )
    return r


def preedit_checks(rec, frames, box, window) -> dict:
    seen, hidden, notes = 0, 0, []
    chips = {}
    for label, ref in COMPOSING.items():
        m = rec.moment(label)
        if m is None or ref not in frames:
            continue
        # The box is found on the frame before the composition: an input
        # method window drawn just under the input looks like a box too.
        # Its windows break lines, so their borders aren't taken for it.
        b = find_box(frames[ref], window, m.im_windows) or box
        found = chip(frames[label], frames[ref], b, m.im_windows)
        chips[label] = found
        seen += found is not None
        hint = ocr(frames[label], found) if found else ""
        if found:
            what = "shaded at x%d-%d" % (found[0], found[2])
        elif row_hidden(m.im_windows, b):
            what = "none to see: the input method's window covers the text row"
            hidden += 1
        else:
            what = "none"
        notes.append(f"{label}: {what}" + (f" (OCR: {hint})" if hint else ""))
    total = len(chips)
    r = {
        "preedit_inline": Result(
            "pass" if seen == total and total else "fail",
            f"{seen}/{total} compositions drawn inline"
            + (f", {hidden} hidden under the input method's window" if hidden else "")
            + "; " + "; ".join(notes),
        )
    }
    if "cancel_after" in frames and "zh_commit" in frames:
        windows = rec.moment("cancel_after").im_windows + rec.moment("zh_commit").im_windows
        diff, span = same_input(frames["cancel_after"], frames["zh_commit"], box, windows)
        r["cancel_clears"] = Result(
            "pass" if diff < 40 else "fail",
            f"{diff} pixels of the input differ from before the composition"
            + (f", at x{span[0]}-{span[1]}" if span and diff >= 40 else ""),
        )
    long = chips.get("long_preedit")
    if long:
        windows = rec.moment("long_preedit").im_windows
        b = find_box(frames[COMPOSING["long_preedit"]], window, windows) or box
        # The shade is clipped to the box, so one that reaches its edge
        # is a composition cut off there.
        inside = long[2] < b.x1 - 8 and long[0] >= b.x0
        r["long_preedit_inside"] = Result(
            "pass" if inside else "fail",
            f"shade x{long[0]}-{long[2]}, box x{b.x0}-{b.x1}"
            + ("" if inside else ": it reaches the box's edge and is cut off there"),
        )
    elif row_hidden(rec.moment("long_preedit").im_windows if rec.moment("long_preedit") else [], box):
        r["long_preedit_inside"] = Result("n/a", "the input method's window covers the text row, so it can't be seen")
    else:
        r["long_preedit_inside"] = Result("fail", "the long composition was not drawn in the input")
    r["_chips"] = Result("n/a", repr(chips))
    return r


def wrap_checks(rec, frames, window) -> dict:
    if "wrap" not in frames:
        return {}
    img = frames["wrap"]
    b = find_box(img, window)
    if b is None:
        return {"wrap": Result("fail", "no input box found after the long line")}
    rows = text_rows(img, b)
    right = text_right(img, b)
    ok = len(rows) >= 3 and right < b.x1 - 1
    return {
        "wrap": Result(
            "pass" if ok else "fail",
            f"{len(rows)} text rows in a box x{b.x0}-{b.x1} y{b.y0}-{b.y1}; text ends at x{right}",
        )
    }


def caret_row(frames, rec, box, window):
    """The y range of the input's last text row while composing: the
    shade's, else the box's inside."""
    for label in ("jp_preedit", "jp_converted"):
        m = rec.moment(label)
        if m and label in frames:
            found = chip(frames[label], frames["empty"], box, m.im_windows)
            if found:
                return found[1], found[3]
    x0, y0, x1, y1 = box.inner()
    return y0, y1


def candidate_checks_x11(rec, frames, box, window) -> dict:
    top, bottom = caret_row(frames, rec, box, window)
    notes, near, covering, shown = [], 0, 0, 0
    for label in ("jp_preedit", "jp_candidates", "zh_preedit", "cancel_preedit", "bs_preedit", "long_preedit"):
        m = rec.moment(label)
        if m is None:
            continue
        for wx, wy, ww, wh in m.im_windows:
            shown += 1
            below = bottom - 2 <= wy <= bottom + 40
            above = top - 40 <= wy + wh <= top + 2
            covers = wy < bottom and wy + wh > top
            beside = box.x0 - 60 <= wx <= box.x1
            near += (below or above) and beside and not covers
            covering += covers
            notes.append(f"{label}: {ww}x{wh} at {wx},{wy}" + (" covers the text row" if covers else ""))
    if not shown:
        return {"candidate_near_caret": Result("fail", "no input method window was shown")}
    return {
        "candidate_near_caret": Result(
            "pass" if near == shown else "fail",
            f"text row y{top}-{bottom}; {near}/{shown} windows beside it; " + "; ".join(notes),
        ),
        "candidate_clear_of_text": Result(
            "pass" if covering == 0 else "fail", f"{covering}/{shown} windows cover the composed text"
        ),
    }


def candidate_checks_wayland(session, rec, frames, box, window) -> dict:
    log = session.root / "app.log"
    first = rec.moments[0].log_offset if rec.moments else 0
    events = protocol(log, first, log.stat().st_size if log.exists() else 0)
    preedits = [a for out, name, a in events if not out and name == "preedit_string" and not a.startswith("nil")]
    commits = [a for out, name, a in events if not out and name == "commit_string"]
    rects = [tuple(int(v) for v in a.split(", ")) for out, name, a in events if out and name == "set_cursor_rectangle"]
    top, bottom = caret_row(frames, rec, box, window)
    line = bottom - top
    good = [r for r in rects if abs(r[3] - line) <= 6 and box.x0 <= r[0] <= box.x1 + 1 and r[1] <= top + 2]
    bad = sorted(set(rects) - set(good))
    long = rec.moment("long_preedit")
    if long is not None:
        before = rec.moments[rec.moments.index(long) - 1].log_offset
        xs = [int(a.split(", ")[0]) for out, name, a in protocol(log, before, long.log_offset)
              if out and name == "set_cursor_rectangle"]
        past = [x for x in xs if x > box.x1]
        if past:
            extra = {"long_preedit_caret": Result(
                "fail", f"while composing at the end of the line the caret went to x{max(past)}, past the box's right edge x{box.x1}"
            )}
        elif xs:
            extra = {"long_preedit_caret": Result("pass", f"caret stayed in the box (up to x{max(xs)})")}
        else:
            extra = {"long_preedit_caret": Result("n/a", "the app sent no cursor rectangle (no input method)")}
    else:
        extra = {}
    return extra | {
        "ime_events": Result(
            "pass" if preedits and commits else "fail",
            f"{len(preedits)} preedit_string and {len(commits)} commit_string events reached the app",
        ),
        "cursor_rect": Result(
            "pass" if rects and len(good) == len(rects) else "fail",
            f"{len(good)}/{len(rects)} cursor rectangles on the text row y{top}-{bottom} inside the box"
            + (f"; e.g. {rects[-1]}" if rects else "")
            + (f"; off: {bad[:4]}" if bad else ""),
        ),
        "candidate_near_caret": Result(
            "n/a", "sway 1.9 draws no input method popups (zwp_input_popup_surface_v2), so there is no candidate window to see"
        ),
    }
