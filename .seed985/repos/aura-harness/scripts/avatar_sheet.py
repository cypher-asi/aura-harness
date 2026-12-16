#!/usr/bin/env python3
"""Draw the rule-trace avatar sample sheets and print their test vectors.

    python3 scripts/avatar_sheet.py            # writes docs/avatars/*.svg
    python3 scripts/avatar_sheet.py --vectors  # prints the grids Rust asserts

The rule itself is in `avatar_gen.py` and `docs/generative-avatars.md`.
Every tile is drawn with exactly the rectangles the desktop would draw
(the quad recipe in the doc), so the sheet is the spec, rendered.
Standard library only.
"""

from __future__ import annotations

import argparse
import itertools
import pathlib
import sys

import avatar_gen as gen
from avatar_alternatives import alternatives_svg
from avatar_svg import Svg, THEMES, rule_tile, terminal_tile

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "avatars"

AGENTS = ("COO2", "ENG25", "RUS404", "RUS405", "RUS406", "RUS407",
          "RUS384", "RUS352", "UDE1", "AGE1325", "RE36", "WK1")
HUMAN = "n3o"
SIZES = (104, 52, 36, 28, 20, 16, 12, 6)
SIZE_NOTES = {104: "40 pt", 52: "20 pt", 36: "14 pt", 28: "11 pt", 20: "8 pt",
              16: "", 12: "", 6: ""}
ROW_H = 120
LABEL_W = 120
GAP = 24
TERM_W = 4 * 8.4

VECTOR_KEYS = (("RUS404", False), ("RUS405", False), ("COO2", False),
               ("RE36 \u21a9", False), ("n3o", True), ("You", True))


def members():
    return [(code, gen.avatar(code, False)) for code in AGENTS] + [(HUMAN, gen.avatar(HUMAN, True))]


def panel_width() -> float:
    return LABEL_W + sum(SIZES) + GAP * len(SIZES) + TERM_W + 20


def draw_panel(svg: Svg, x0: float, y0: float, theme_name: str, rows) -> float:
    theme = THEMES[theme_name]
    height = 70 + ROW_H * len(rows) + 300
    svg.rect(x0, y0, panel_width() + 20, height, theme["background"])
    svg.text(x0 + 20, y0 + 30, f"{theme_name} theme", theme["text"], 15, sans=True)
    x = x0 + 20 + LABEL_W
    for side in SIZES:
        svg.text(x, y0 + 58, f"{side}", theme["muted"], 12)
        if SIZE_NOTES[side]:
            svg.text(x + 26, y0 + 58, SIZE_NOTES[side], theme["faint"], 11)
        x += side + GAP
    svg.text(x, y0 + 58, "4\u00d72", theme["muted"], 12)
    y = y0 + 70
    for code, av in rows:
        mid = y + ROW_H / 2
        svg.text(x0 + 20, mid - 2, code, theme["text"], 13)
        kind = "human" if av.human else f"rule {av.rule} {gen.ORIENT_NAMES[av.way]}"
        svg.text(x0 + 20, mid + 16, kind, theme["muted"], 11)
        x = x0 + 20 + LABEL_W
        for side in SIZES:
            rule_tile(svg, x, round(mid - side / 2), av, side, theme)
            x += side + GAP
        terminal_tile(svg, x, round(mid - 18), av, theme)
        y += ROW_H
    chat_rows(svg, x0 + 20, y + 20, theme, dict(rows))
    return height


def chat_rows(svg: Svg, x: float, y: float, theme, avatars) -> None:
    """Message rows as the desktop chat draws them at 14 pt: a 36 px avatar
    in the gutter, the name and time on its top line, the text under it."""
    svg.text(x, y, "In a channel's chat, 14 pt", theme["muted"], 12, sans=True)
    lines = (("n3o", "9:41 AM", "Can someone take the flaky merge test?"),
             ("COO2", "9:42 AM", "RUS405 has it; RUS404 reviews."),
             ("RUS405", "9:44 AM", "Found it: the runner raced the fetch."),
             ("RUS404", "9:51 AM", "Reviewed and approved."),
             ("ENG25", "9:53 AM", "Shipped to the queue."))
    top = y + 20
    for name, time, body in lines:
        rule_tile(svg, x, top, avatars[name], 36, theme)
        tx = x + 36 + 14
        svg.text(tx, top + 14, name, theme["text"], 15.4, sans=True)
        svg.text(tx + 8.6 * len(name) + 10, top + 14, time, theme["muted"], 12.3, sans=True)
        svg.text(tx, top + 32, body, theme["text"], 15.4, sans=True)
        top += 50


def sheet_svg(rows) -> str:
    width = 2 * (panel_width() + 20) + 60
    height = 70 + ROW_H * len(rows) + 300 + 110
    svg = Svg(width, height, "#111111")
    svg.text(20, 34, "Rule-trace avatars: one elementary cellular automaton run per member",
             "#f2f2f2", 18, sans=True)
    svg.text(20, 58, "docs/generative-avatars.md \u00b7 drawn by scripts/avatar_sheet.py \u00b7 "
             "agents: light bits on a dark tile, never mirror-symmetric \u00b7 the human: "
             "an inverted, mirror-symmetric tile", "#a6a6a6", 12, sans=True)
    x = 20
    for name in ("night", "day"):
        draw_panel(svg, x, 90, name, rows)
        x += panel_width() + 40
    return svg.finish()


def check(rows) -> None:
    """Every bit inside the tile at every whole size from 1 to 120 px, for
    the samples and a few thousand more codes."""
    population = [gen.avatar(f"{p}{n}", False) for p in ("RUS", "ENG", "CO") for n in range(100)]
    population += [gen.avatar(f"user{n}", True) for n in range(100)]
    for av in [av for _, av in rows] + population:
        for side in range(1, 121):
            gen.check_geometry(av, gen.layout(side))


def distinctness(rows) -> None:
    pairs = list(itertools.combinations(rows, 2))
    full = min((gen.hamming(a.grid, b.grid), ca, cb) for (ca, a), (cb, b) in pairs)
    small = min((gen.hamming(a.pooled(), b.pooled()), ca, cb) for (ca, a), (cb, b) in pairs)
    print(f"closest pair at 8x8: {full[1]} / {full[2]}, {full[0]} of 64 cells differ")
    print(f"closest pair at 4x4: {small[1]} / {small[2]}, {small[0]} of 16 cells differ")


def vectors() -> None:
    for sender, human in VECTOR_KEYS:
        key = gen.key_of(sender)
        fnv = gen.fnv1a64(key.encode("utf-8"))
        av = gen.avatar(sender, human)
        print(f"sender {sender!r} human={str(human).lower()} key {key!r}")
        print(f"  fnv1a64 {fnv:#018x}  seed {gen.mix64(fnv):#018x}  first word {gen.Words(key).next():#018x}")
        print(f"  attempt {av.attempt}  rule {av.rule}  {gen.ORIENT_NAMES[av.way]}  row0 {av.row0:#04x}")
        grids = itertools.zip_longest(gen.as_text(av.grid), gen.as_text(av.pooled()), fillvalue="")
        for full, small in grids:
            print(f"    {full}   {small}".rstrip())


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--vectors", action="store_true", help="print the test vectors and exit")
    args = parser.parse_args()
    if args.vectors:
        vectors()
        return 0
    rows = members()
    check(rows)
    distinctness(rows)
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "sheet.svg").write_text(sheet_svg(rows), encoding="utf-8")
    (OUT / "alternatives.svg").write_text(alternatives_svg(), encoding="utf-8")
    print(f"wrote {OUT / 'sheet.svg'} and {OUT / 'alternatives.svg'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
