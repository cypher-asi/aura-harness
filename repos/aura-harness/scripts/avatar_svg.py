"""SVG drawing for the avatar sheets: the theme's grays, and a tile drawn
with exactly the quads the desktop's recipe gives (docs/generative-avatars.md)."""

from __future__ import annotations

from xml.sax.saxutils import escape

import avatar_gen as gen

# The theme tokens the avatars may use, as the two shipped themes set them
# (aura-ui-widgets themes/cyber.rs and themes/day.rs).
THEMES = {
    "night": {"background": "#191919", "surface": "#242424", "faint": "#5a5a5a",
              "muted": "#808080", "text": "#f2f2f2"},
    "day": {"background": "#f7f7f7", "surface": "#ececec", "faint": "#c4c4c4",
            "muted": "#6e6e6e", "text": "#222222"},
}

# Which token each tier is drawn in: (agent, human).
TIER_TOKENS = {
    "ground": ("surface", "text"),
    gen.BRIGHT: ("text", "background"),
    gen.MID: ("muted", "faint"),
    gen.DIM: ("faint", "muted"),
    "border": ("faint", "faint"),
    "solid": ("muted", "text"),
}

MONO = "Geist Mono, JetBrains Mono, ui-monospace, Menlo, monospace"
SANS = "Inter, -apple-system, Segoe UI, system-ui, sans-serif"


def token(role, human: bool, theme) -> str:
    agent_token, human_token = TIER_TOKENS[role]
    return theme[human_token if human else agent_token]


class Svg:
    def __init__(self, width: float, height: float, page: str) -> None:
        self.width, self.height = width, height
        self.parts = [f'<rect width="{width:g}" height="{height:g}" fill="{page}"/>']

    def rect(self, x, y, w, h, fill, rx=0, crisp=False) -> None:
        extra = f' rx="{rx:g}"' if rx else ""
        extra += ' shape-rendering="crispEdges"' if crisp else ""
        self.parts.append(f'<rect x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" fill="{fill}"{extra}/>')

    def text(self, x, y, body, fill, size, sans=False) -> None:
        family = SANS if sans else MONO
        self.parts.append(
            f'<text x="{x:g}" y="{y:g}" fill="{fill}" font-family="{family}" '
            f'font-size="{size:g}">{escape(body)}</text>')

    def raw(self, element: str) -> None:
        self.parts.append(element)

    def boxes(self, fill: str, rects) -> None:
        """Unrounded rectangles of one color as one path, to keep the file small."""
        if not rects:
            return
        d = "".join(f"M{x:g} {y:g}h{w:g}v{h:g}h{-w:g}z" for x, y, w, h in rects)
        self.parts.append(f'<path d="{d}" fill="{fill}" shape-rendering="crispEdges"/>')

    def finish(self) -> str:
        head = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{self.width:g}" '
                f'height="{self.height:g}" viewBox="0 0 {self.width:g} {self.height:g}">')
        return "\n".join([head, *self.parts, "</svg>", ""])


def frame(svg: Svg, x, y, side: int, ground: str, border: str) -> gen.Layout:
    """The tile's frame as the desktop draws it: a border quad, then the
    ground quad a pixel inside it (one quad, no border, under 16 px)."""
    lay = gen.layout(side)
    if lay.border:
        svg.rect(x, y, side, side, border, lay.radius)
        svg.rect(x + 1, y + 1, side - 2, side - 2, ground, lay.inner_radius)
    else:
        svg.rect(x, y, side, side, ground, lay.radius)
    return lay


def rule_tile(svg: Svg, x, y, av: gen.Avatar, side: int, theme) -> None:
    """One avatar at `side` pixels, its top-left at (x, y)."""
    human = av.human
    lay = gen.layout(side)
    if lay.kind == "solid":
        svg.rect(x, y, side, side, token("solid", human, theme), lay.radius)
        return
    frame(svg, x, y, side, token("ground", human, theme), token("border", human, theme))
    by_color: dict[str, list] = {}
    for left, top, w, h, tier in gen.bit_rects(av, lay):
        by_color.setdefault(token(tier, human, theme), []).append((x + left, y + top, w, h))
    for fill, rects in by_color.items():
        svg.boxes(fill, rects)


def terminal_tile(svg: Svg, x, y, av: gen.Avatar, theme, cell_w=8.4, cell_h=18) -> None:
    """The terminal's 4 x 2 cells at 14 pt, each a `▀`: the foreground is
    the pooled pixel above, the background the one below."""
    human = av.human
    grid = av.pooled()
    by_color: dict[str, list] = {}
    for row in range(2):
        for col in range(4):
            for half in range(2):
                tier = grid[2 * row + half][col]
                role = "ground" if tier == gen.GROUND else tier
                by_color.setdefault(token(role, human, theme), []).append(
                    (round(x + col * cell_w, 1), y + row * cell_h + half * cell_h // 2,
                     cell_w, cell_h // 2))
    for fill, rects in by_color.items():
        svg.boxes(fill, rects)
