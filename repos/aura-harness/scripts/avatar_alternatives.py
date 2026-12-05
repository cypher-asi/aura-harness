"""The styles considered and rejected for the avatars, drawn side by side
with the chosen rule trace (docs/avatars/alternatives.svg). Each is seeded
by the same key and words as the rule trace, so only the style differs."""

from __future__ import annotations

import math

import avatar_gen as gen
from avatar_svg import Svg, THEMES, frame, rule_tile

MEMBERS = (("COO2", False), ("RUS404", False), ("RUS405", False), ("n3o", True))
SIZES = (52, 20)
ROW_H = 92
LABEL_W = 230
REASON_X = LABEL_W + len(MEMBERS) * (sum(SIZES) + 40) + 20
BAYER = ((0, 32, 8, 40, 2, 34, 10, 42), (48, 16, 56, 24, 50, 18, 58, 26),
         (12, 44, 4, 36, 14, 46, 6, 38), (60, 28, 52, 20, 62, 30, 54, 22),
         (3, 35, 11, 43, 1, 33, 9, 41), (51, 19, 59, 27, 49, 17, 57, 25),
         (15, 47, 7, 39, 13, 45, 5, 37), (63, 31, 55, 23, 61, 29, 53, 21))


def words(code: str) -> list[int]:
    stream = gen.Words(gen.key_of(code))
    return [stream.next() for _ in range(4)]


def bits_tile(svg, x, y, side, theme, grid, light):
    """`grid` (n x n of 0..3 levels) as square bits on the agent frame."""
    frame(svg, x, y, side, theme["surface"], theme["faint"])
    n = len(grid)
    pad = max(2, round(side / 18))
    pitch = (side - 2 * pad) // n
    gap = max(1, round(pitch / 4)) if pitch > 2 else 0
    off = (side - n * pitch) // 2
    colors = (None, theme["faint"], theme["muted"], light)
    for j, line in enumerate(grid):
        for i, level in enumerate(line):
            if level:
                svg.rect(x + off + i * pitch, y + off + j * pitch, pitch - gap, pitch - gap,
                         colors[level], crisp=True)


def identicon(code):
    w = words(code)[0]
    grid = []
    for j in range(5):
        half = [3 if (w >> (j * 3 + i)) & 1 else 0 for i in range(3)]
        grid.append(half + half[1::-1])
    return grid


def dither(code, n):
    w = words(code)[0]
    angle = (w & 0xFF) / 256 * 2 * math.pi
    bias = ((w >> 8) & 0xFF) / 256 - 0.5
    grid = [[0] * 8 for _ in range(8)]
    for j in range(8):
        for i in range(8):
            v = 0.5 + bias + 0.12 * ((i - 3.5) * math.cos(angle) + (j - 3.5) * math.sin(angle))
            grid[j][i] = 3 if v * 64 > BAYER[j][i] else 0
    if n == 8:
        return grid
    # Pooled, a block's share of lit cells is the level it averages to.
    return [[sum(grid[2 * j + a][2 * i + b] for a in (0, 1) for b in (0, 1)) // 4
             for i in range(4)] for j in range(4)]


def life(code):
    w = words(code)[0]
    grid = [[(w >> (j * 8 + i)) & 1 for i in range(8)] for j in range(8)]
    for _ in range(3):
        grid = [[1 if (n := sum(grid[(j + a) % 8][(i + b) % 8] for a in (-1, 0, 1)
                                for b in (-1, 0, 1)) - grid[j][i]) == 3 or (grid[j][i] and n == 2)
                 else 0 for i in range(8)] for j in range(8)]
    return [[3 * c for c in line] for line in grid]


def glyphs(svg, x, y, side, theme, code):
    frame(svg, x, y, side, theme["surface"], theme["faint"])
    text = f"{words(code)[0]:016x}"
    size = side / 3.2
    for j in range(2):
        chunk = text[j * 2: j * 2 + 2]
        svg.text(x + side * 0.2, y + side * (0.45 + j * 0.36), chunk, theme["text"], round(size, 1))


def stroke(svg, points, color, width):
    path = " ".join(f"{px:.1f},{py:.1f}" for px, py in points)
    svg.raw(f'<polyline points="{path}" fill="none" stroke="{color}" stroke-width="{width:g}" '
            'stroke-linejoin="round" stroke-linecap="round"/>')


def wave(svg, x, y, side, theme, code):
    frame(svg, x, y, side, theme["surface"], theme["faint"])
    w = words(code)[0]
    f1, f2, ph = 1 + (w & 3), 3 + ((w >> 2) & 3), (w >> 4 & 0xFF) / 40
    pts = [(x + side * (0.12 + 0.76 * t / 40),
            y + side * (0.5 + 0.22 * math.sin(f1 * t / 6 + ph) + 0.1 * math.sin(f2 * t / 6)))
           for t in range(41)]
    stroke(svg, pts, theme["text"], max(1, side / 26))


def lissajous(svg, x, y, side, theme, code):
    frame(svg, x, y, side, theme["surface"], theme["faint"])
    w = words(code)[0]
    a, b, ph = 1 + (w & 3), 2 + ((w >> 2) & 3), (w >> 4 & 0xFF) / 40
    pts = [(x + side * (0.5 + 0.36 * math.sin(a * t / 40 + ph)),
            y + side * (0.5 + 0.36 * math.sin(b * t / 40))) for t in range(0, 252)]
    stroke(svg, pts, theme["muted"], 1)


def truchet(svg, x, y, side, theme, code):
    lay = frame(svg, x, y, side, theme["surface"], theme["faint"])
    w = words(code)[0]
    n, pad = 4, max(2, round(side / 18))
    t = (side - 2 * pad) / n
    for j in range(n):
        for i in range(n):
            x0, y0 = x + pad + i * t, y + pad + j * t
            if (w >> (j * n + i)) & 1:
                d = f"M{x0 + t / 2:.1f},{y0:.1f} A{t / 2:.1f},{t / 2:.1f} 0 0 1 {x0 + t:.1f},{y0 + t / 2:.1f} " \
                    f"M{x0:.1f},{y0 + t / 2:.1f} A{t / 2:.1f},{t / 2:.1f} 0 0 0 {x0 + t / 2:.1f},{y0 + t:.1f}"
            else:
                d = f"M{x0 + t / 2:.1f},{y0:.1f} A{t / 2:.1f},{t / 2:.1f} 0 0 0 {x0:.1f},{y0 + t / 2:.1f} " \
                    f"M{x0 + t:.1f},{y0 + t / 2:.1f} A{t / 2:.1f},{t / 2:.1f} 0 0 1 {x0 + t / 2:.1f},{y0 + t:.1f}"
            svg.raw(f'<path d="{d}" fill="none" stroke="{theme["text"]}" stroke-width="{max(1, side / 30):g}"/>')
    return lay


STYLES = (
    ("Rule trace (chosen)", "One automaton run per member: legible from 104 px to 4x2 cells,"
     " reads as computation, quads only.", None),
    ("Mirrored identicon 5x5", "Legible, but it is GitHub's look with nothing computational;"
     " kept only as the human's symmetry.", "identicon"),
    ("Ordered (Bayer) dither", "Averages to the same flat gray at 20 px and in 4x2 cells,"
     " so members blur together.", "dither"),
    ("Glyph matrix", "Text in the avatar is mush under ~8 px, competes with the name"
     " beside it, and cannot fit 4x2 cells.", "glyphs"),
    ("Signal / wave trace", "Needs strokes the scene has no quad for; at 20 px every"
     " trace is the same squiggle.", "wave"),
    ("Plotter lines (Lissajous)", "Lovely at 104 px, unreadable under 36 px, needs"
     " anti-aliased strokes, reads hand-drawn.", "lissajous"),
    ("Truchet tiles", "Arcs need masks the scene lacks; small, the result is"
     " decorative noise.", "truchet"),
    ("Game of Life snapshot", "Random 8x8 soups die out or blob; a still frame"
     " does not read as a trace.", "life"),
)


def draw(svg, style, x, y, side, theme, code, human):
    light = theme["text"]
    if style is None:
        rule_tile(svg, x, y, gen.avatar(code, human), side, theme)
    elif style == "identicon":
        bits_tile(svg, x, y, side, theme, identicon(code), light)
    elif style == "dither":
        bits_tile(svg, x, y, side, theme, dither(code, 8 if side >= 28 else 4), light)
    elif style == "life":
        bits_tile(svg, x, y, side, theme, life(code), light)
    else:
        {"glyphs": glyphs, "wave": wave, "lissajous": lissajous, "truchet": truchet}[style](
            svg, x, y, side, theme, code)


def alternatives_svg() -> str:
    theme = THEMES["night"]
    width = REASON_X + 560
    height = 110 + ROW_H * len(STYLES)
    svg = Svg(width, height, theme["background"])
    svg.text(20, 34, "Avatar styles considered: the same four members in each, at 52 and 20 px",
             theme["text"], 18, sans=True)
    x = 20 + LABEL_W
    for code, _ in MEMBERS:
        svg.text(x, 74, code, theme["muted"], 12)
        x += sum(SIZES) + 40
    y = 90
    for name, reason, style in STYLES:
        svg.text(20, y + 30, name, theme["text"], 13, sans=True)
        x = 20 + LABEL_W
        for code, human in MEMBERS:
            draw(svg, style, x, y, 52, theme, code, human)
            draw(svg, style, x + 52 + 12, y + 16, 20, theme, code, human)
            x += sum(SIZES) + 40
        svg.text(REASON_X, y + 30, reason, theme["muted"], 12, sans=True)
        y += ROW_H
    return svg.finish()
