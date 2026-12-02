// Renders the icon shortlist preview in docs/icon-shortlist.md: the same
// fourteen icons from each candidate set, on the cyber theme's background
// at the sizes the UI uses, next to the glyphs we draw today.
//
// resvg rasterizes with tiny-skia, as the desktop does, so these pixels are
// close to what the window would show. Run it from a scratch folder:
//
//   cd "$(mktemp -d)" && npm i @resvg/resvg-js
//   node /path/to/repos/aura-harness/docs/icons/preview.mjs
//
// It fetches the SVGs at pinned versions from jsDelivr (cached in ./cache),
// writes shortlist.png and shortlist@2x.png next to this script and prints
// how crisp each set is at each size.

import { createRequire } from "node:module";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(join(process.cwd(), "noop.js"));
const { Resvg } = require("@resvg/resvg-js");

const HERE = dirname(fileURLToPath(import.meta.url));
const FONTS = join(HERE, "../../crates/surface/aura-desktop/assets/fonts");
const CDN = "https://cdn.jsdelivr.net/npm";

// The cyber theme (aura-ui-widgets/src/themes/cyber.rs).
const BG = "#191919";
const LIGHT = "#f2f2f2";
const SILVER = "#b3b3b3";
const GRAY = "#808080";
const DIM = "#5a5a5a";
const RULE = "#2e2e2e";
const ACCENT = "#01f4cb";

const ROLES = [
  "chevron", "plus", "close", "send", "stop", "attach", "file",
  "image", "folder", "settings", "search", "inbox", "agent", "status",
];

const SETS = [
  {
    name: "IBM Carbon",
    meta: "Apache-2.0 · @carbon/icons 11.92 · ~2,640 · 32 grid, 2-unit square-ended line",
    url: (n) => `${CDN}/@carbon/icons@11.92.0/svg/32/${n}.svg`,
    icons: [
      "chevron--right", "add", "close", "send", "stop", "attachment", "document",
      "image", "folder", "settings", "search", "email", "bot", "circle--filled",
    ],
  },
  {
    name: "Pixelarticons",
    meta: "MIT · pixelarticons 2.4.2 · ~1,036 · 24 grid, 2 px pixel line",
    url: (n) => `${CDN}/pixelarticons@2.4.2/svg/${n}.svg`,
    icons: [
      "chevron-right", "plus", "close", "send", "stop", "attachment", "file",
      "image", "folder", "settings-cog", "search", "inbox", "robot", "circle",
    ],
  },
  {
    name: "Iconoir",
    meta: "MIT · iconoir 7.12.2 · ~1,380 · 24 grid, 1.5 stroke, round caps",
    url: (n) => `${CDN}/iconoir@7.12.2/icons/regular/${n}.svg`,
    icons: [
      "nav-arrow-right", "plus", "xmark", "send", "square", "attachment", "page",
      "media-image", "folder", "settings", "search", "mail-in", "cpu", "circle",
    ],
  },
  {
    name: "Teenyicons",
    meta: "MIT · teenyicons 0.4.1 · ~600 outline · 15 grid, 1-unit line",
    url: (n) => `${CDN}/teenyicons@0.4.1/outline/${n}.svg`,
    icons: [
      "right", "add", "x", "send", "stop", "attach", "file",
      "image", "folder", "cog", "search", "inbox", "robot", "circle",
    ],
  },
];

// Today's glyphs for the same roles; null where nothing is drawn now.
const TODAY = ["▸", "+", "✕", "→", "■", null, null, null, "🗀", null, null, "✉", null, "●"];

const SIZES = [12, 16, 24];
const ROW_HEIGHT = { 12: 24, 16: 28, 24: 36 };
const MARGIN = 32;
const LABEL = 150;
const COLUMN = 52;
const WIDTH = MARGIN * 2 + LABEL + COLUMN * ROLES.length;
const LEFT = MARGIN + LABEL;
const MONO = "Geist Mono";

async function fetchIcon(url) {
  const cache = join(process.cwd(), "cache");
  mkdirSync(cache, { recursive: true });
  const file = join(cache, url.replace(/[^a-z0-9.]+/gi, "_"));
  if (existsSync(file)) return readFileSync(file, "utf8");
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const text = await response.text();
  writeFileSync(file, text);
  return text;
}

// The icon's SVG nested at (x, y), `size` pixels square, in `color`.
function place(svg, x, y, size, color) {
  const body = svg.replace(/<\?xml[^>]*>/, "").replace(/<!--[\s\S]*?-->/g, "").trim();
  return body.replace(/<svg\b([^>]*)>/, (_, attrs) => {
    let kept = attrs.replace(/\s(width|height|x|y|class|id)="[^"]*"/g, "");
    // Carbon leaves fill to the page; the others say currentColor.
    if (!/\sfill="/.test(kept)) kept += ` fill="${color}"`;
    return `<svg${kept} x="${x}" y="${y}" width="${size}" height="${size}" color="${color}">`;
  });
}

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");
const text = (x, y, s, { size = 12, fill = GRAY, family = MONO, anchor = "start" } = {}) =>
  `<text x="${x}" y="${y}" font-family="${family}, DejaVu Sans, Symbola" font-size="${size}" ` +
  `fill="${fill}" text-anchor="${anchor}">${esc(s)}</text>`;
const rule = (y) => `<rect x="${MARGIN}" y="${y}" width="${WIDTH - 2 * MARGIN}" height="1" fill="${RULE}"/>`;
const columnX = (i, size) => LEFT + i * COLUMN + Math.floor((COLUMN - size) / 2);
const colorOf = (role) => (role === "status" ? ACCENT : SILVER);

function header(out, y) {
  out.push(text(MARGIN, y + 22, "Icon shortlist: outline sets on the cyber theme", {
    size: 20, fill: LIGHT, family: "Inter",
  }));
  out.push(text(MARGIN, y + 44, "#191919 background, silver icons, accent status. 1x pixels; see shortlist@2x.png for HiDPI.", {
    size: 12, family: "Inter",
  }));
  y += 72;
  ROLES.forEach((role, i) => {
    out.push(text(LEFT + i * COLUMN + COLUMN / 2, y, role, { size: 10, fill: DIM, anchor: "middle" }));
  });
  return y + 10;
}

function bandTitle(out, y, name, meta) {
  out.push(rule(y));
  out.push(text(MARGIN, y + 26, name, { size: 15, fill: LIGHT, family: "Inter" }));
  out.push(text(MARGIN + 150, y + 26, meta, { size: 11 }));
  return y + 38;
}

// A list row and the chat input, the two places most of these icons land.
function contextRow(out, y, glyph) {
  const mid = y + 14;
  out.push(text(MARGIN, mid + 4, "in use", { size: 11, fill: DIM }));
  const x = LEFT + 4;
  glyph("chevron", x, mid, 12);
  glyph("agent", x + 20, mid, 16);
  out.push(text(x + 44, mid + 5, "RUS229", { size: 14, fill: SILVER }));
  out.push(text(x + 104, mid + 5, "rust-engineer", { size: 14 }));
  glyph("status", x + 226, mid, 12);
  const box = x + 262;
  const end = WIDTH - MARGIN;
  out.push(`<rect x="${box + 0.5}" y="${y + 0.5}" width="${end - box - 1}" height="27" rx="4" fill="none" stroke="${DIM}"/>`);
  glyph("plus", box + 8, mid, 16);
  glyph("attach", box + 32, mid, 16);
  out.push(text(box + 58, mid + 5, "Ask anything", { size: 14 }));
  glyph("stop", end - 52, mid, 16);
  glyph("send", end - 28, mid, 16);
  return y + 40;
}

function todayBand(out, y) {
  y = bandTitle(out, y, "Today", "Unicode in DejaVu Sans Mono 14 px, as a terminal shows it; the desktop sketches ▸ 🗀 ●");
  const mid = y + 14;
  // Geist Mono maps ✉ to an empty glyph, so today's set is shown in a
  // common terminal font instead.
  const terminal = { size: 14, family: "DejaVu Sans Mono", anchor: "middle" };
  out.push(text(MARGIN, mid + 4, "14 px font", { size: 11, fill: DIM }));
  TODAY.forEach((g, i) => {
    const cx = LEFT + i * COLUMN + COLUMN / 2;
    out.push(g
      ? text(cx, mid + 5, g, { ...terminal, fill: colorOf(ROLES[i]) })
      : text(cx, mid + 5, "—", { ...terminal, fill: RULE }));
  });
  y += 32;
  const glyph = (role, x, cy, size) => {
    const g = TODAY[ROLES.indexOf(role)];
    if (g) out.push(text(x + size / 2, cy + 5, g, { ...terminal, fill: colorOf(role) }));
  };
  return contextRow(out, y, glyph) + 8;
}

function setBand(out, y, set, svgs) {
  y = bandTitle(out, y, set.name, set.meta);
  for (const size of SIZES) {
    const h = ROW_HEIGHT[size];
    out.push(text(MARGIN, y + h / 2 + 4, `${size} px`, { size: 11, fill: DIM }));
    ROLES.forEach((role, i) => {
      const top = y + Math.floor((h - size) / 2);
      out.push(place(svgs[i], columnX(i, size), top, size, colorOf(role)));
    });
    y += h;
  }
  const glyph = (role, x, cy, size) => {
    out.push(place(svgs[ROLES.indexOf(role)], x, Math.round(cy - size / 2), size, colorOf(role)));
  };
  return contextRow(out, y + 6, glyph) + 8;
}

function render(svg, zoom) {
  const resvg = new Resvg(svg, {
    fitTo: { mode: "zoom", value: zoom },
    font: {
      fontFiles: [
        "GeistMono-Regular.ttf", "Inter-Regular.ttf", "Inter-Medium.ttf",
      ].map((f) => join(FONTS, f)),
      loadSystemFonts: true,
      defaultFontFamily: MONO,
    },
  });
  return resvg.render();
}

// Fully-on and inked pixel counts of one icon at `size`, placed (dx, dy)
// past a whole pixel.
function coverage(icon, size, dx, dy) {
  const sheet = `<svg xmlns="http://www.w3.org/2000/svg" width="${size + 1}" height="${size + 1}">` +
    `${place(icon, dx, dy, size, "#ffffff")}</svg>`;
  const pixels = render(sheet, 1).pixels;
  let full = 0;
  let inked = 0;
  for (let i = 3; i < pixels.length; i += 4) {
    if (pixels[i] > 0) inked += 1;
    if (pixels[i] >= 250) full += 1;
  }
  return { full, inked };
}

// Share of inked pixels that are fully on, over a set's icons at `size`:
// placed on whole pixels, or with `snap` at whichever half-pixel offset
// suits each icon best, as a renderer that snaps per icon could.
function crispness(svgs, size, snap) {
  const offsets = snap ? [[0, 0], [0.5, 0], [0, 0.5], [0.5, 0.5]] : [[0, 0]];
  let full = 0;
  let inked = 0;
  for (const icon of svgs) {
    const best = offsets
      .map(([dx, dy]) => coverage(icon, size, dx, dy))
      .reduce((a, b) => (b.full / b.inked > a.full / a.inked ? b : a));
    full += best.full;
    inked += best.inked;
  }
  return Math.round((100 * full) / inked);
}

async function main() {
  const fetched = [];
  for (const set of SETS) {
    fetched.push(await Promise.all(set.icons.map((n) => fetchIcon(set.url(n)))));
  }
  const out = [];
  let y = header(out, MARGIN);
  y = todayBand(out, y);
  SETS.forEach((set, i) => {
    y = setBand(out, y, set, fetched[i]);
  });
  const height = y + MARGIN - 8;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${WIDTH}" height="${height}" ` +
    `viewBox="0 0 ${WIDTH} ${height}"><rect width="100%" height="100%" fill="${BG}"/>${out.join("\n")}</svg>`;
  writeFileSync(join(HERE, "shortlist.png"), render(svg, 1).asPng());
  writeFileSync(join(HERE, "shortlist@2x.png"), render(svg, 2).asPng());
  console.log(`wrote ${WIDTH}x${height} (and 2x) to ${HERE}`);
  console.log("| Set | 12 px | 16 px | 24 px | 32 px |\n|---|---|---|---|---|");
  SETS.forEach((set, i) => {
    const cells = [12, 16, 24, 32].map((s) =>
      `${crispness(fetched[i], s, false)}% (${crispness(fetched[i], s, true)}%)`);
    console.log(`| ${set.name} | ${cells.join(" | ")} |`);
  });
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
