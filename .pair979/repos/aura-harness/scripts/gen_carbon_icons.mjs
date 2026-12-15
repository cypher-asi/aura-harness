// Writes the IBM Carbon outlines the UI draws its icons from:
// crates/ui/aura-ui/src/icon/carbon.rs, and the package's license beside
// it in crates/ui/aura-ui/assets/carbon/LICENSE.
//
//   node repos/aura-harness/scripts/gen_carbon_icons.mjs
//
// It fetches the 32-unit SVGs of the pinned @carbon/icons from jsDelivr and
// keeps only their path data, so nothing but strings is bundled. An icon
// drawn with anything other than plain `<path d>` or a plain `<circle>`,
// which becomes the same circle as two arcs, or a polygon path of `M`,
// `H`, `V` and `L` under a `rotate`, whose points are turned (Carbon's
// `code`), stops it (a rect, a transform past a hundredth of a unit, a
// fill rule or an opacity): the Rust side fills paths with the nonzero
// rule and nothing else.

import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = "11.92.0";
const PACKAGE = `https://cdn.jsdelivr.net/npm/@carbon/icons@${VERSION}`;

// The constant each Carbon icon is kept in, in the order `Icon::ALL` first
// uses them. An icon two variants draw (`chevron--right`, the fold chevron
// and the submenu mark) is listed once.
const ICONS = [
  ["ADD", "add"],
  ["CLOSE", "close"],
  ["SEND", "send"],
  ["STOP", "stop"],
  ["EDIT", "edit"],
  ["COPY", "copy"],
  ["FOLDER", "folder"],
  ["FOLDER_OPEN", "folder--open"],
  ["INBOX", "email"],
  ["ARCHIVE", "archive"],
  ["TOOLS", "tools"],
  ["PLUG", "plug"],
  ["COMPUTER", "screen"],
  ["MENU", "menu"],
  ["MAXIMIZE", "maximize"],
  ["RESTORE", "minimize"],
  ["CLOUD", "cloud"],
  ["HOME", "home"],
  ["ATTACH", "attachment"],
  ["FILE", "document"],
  ["IMAGE", "image"],
  ["SETTINGS", "settings"],
  ["SEARCH", "search"],
  ["AGENT", "bot"],
  ["KEY", "password"],
  ["POWER", "power"],
  ["USER", "user"],
  ["SUBTRACT", "subtract"],
  ["CHEVRON_RIGHT", "chevron--right"],
  ["CHEVRON_DOWN", "chevron--down"],
  ["LAPTOP", "laptop"],
  ["PAUSE", "pause"],
  ["PLAY", "play"],
  ["TRASH_CAN", "trash-can"],
  ["CHECKMARK", "checkmark"],
  ["ACTIVITY", "activity"],
  ["ARROW_UP_RIGHT", "arrow--up-right"],
  ["BRANCH", "branch"],
  ["FLASH", "flash"],
  ["IN_PROGRESS", "in-progress"],
  ["CHECKMARK_OUTLINE", "checkmark--outline"],
  ["MISUSE_OUTLINE", "misuse--outline"],
  ["PENDING", "pending"],
  ["CIRCLE_DASH", "circle-dash"],
  ["DOT_MARK", "dot-mark"],
  ["CARET_RIGHT", "caret--right"],
  ["ARROW_LEFT", "arrow--left"],
  ["CODE", "code"],
  ["CHIP", "chip"],
];

const HERE = dirname(fileURLToPath(import.meta.url));
const CRATE = join(HERE, "../crates/ui/aura-ui");

async function fetchText(url) {
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`${url}: HTTP ${response.status}`);
  }
  return response.text();
}

// The points of `d`, a polygon of absolute `M`, `H`, `V` and `L` closed
// by `z`; anything else stops us.
function polygon(name, d) {
  const tokens = d.match(/[MHVLZz]|-?[\d.]+(?:e-?\d+)?/g) ?? [];
  const points = [];
  let [x, y] = [0, 0];
  let command = null;
  for (let i = 0; i < tokens.length; ) {
    const token = tokens[i];
    if (/^[MHVLZz]$/.test(token)) {
      command = token;
      i += 1;
      if (/^[Zz]$/.test(command)) {
        break;
      }
      continue;
    }
    if (command === "M" || command === "L") {
      [x, y] = [Number(tokens[i]), Number(tokens[i + 1])];
      i += 2;
    } else if (command === "H") {
      x = Number(token);
      i += 1;
    } else if (command === "V") {
      y = Number(token);
      i += 1;
    } else {
      throw new Error(`${name}: only M, H, V and L polygons can be rotated, found ${d}`);
    }
    points.push([x, y]);
  }
  return points;
}

// `d` turned by `rotate(angle cx cy)`, as a polygon of its turned points
// to three decimals.
function rotated(name, d, [angle, cx, cy]) {
  const a = (angle * Math.PI) / 180;
  const [cos, sin] = [Math.cos(a), Math.sin(a)];
  const round = (v) => String(Math.round(v * 1000) / 1000);
  const turned = polygon(name, d).map(([x, y]) => {
    const [dx, dy] = [x - cx, y - cy];
    return `${round(cx + dx * cos - dy * sin)} ${round(cy + dx * sin + dy * cos)}`;
  });
  return `M${turned.join(" ")}z`;
}

// The `d` of every `<path>` in `svg`, refusing anything else drawn.
function paths(name, svg) {
  const body = svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>\s*$/, "");
  const elements = body.match(/<[^>]+>/g) ?? [];
  const out = [];
  for (const raw of elements) {
    // `stroke-width="0"` (Carbon's `branch`) draws nothing more than the
    // fill, so it is dropped.
    const element = raw.replace(/ stroke-width="0"/, "");
    if (/^<title/.test(element) || /^<\/title/.test(element)) {
      continue;
    }
    const circle = element.match(/^<circle cx="([\d.]+)" cy="([\d.]+)" r="([\d.]+)"\s*\/>$/);
    if (circle) {
      const [cx, cy, r] = circle.slice(1).map(Number);
      out.push(`M${cx - r} ${cy}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`);
      continue;
    }
    const turn = element.match(/^<path d="([^"]+)" transform="rotate\(([-\d.]+) ([-\d.]+) ([-\d.]+)\)"\s*\/>$/);
    if (turn) {
      out.push(rotated(name, turn[1], turn.slice(2).map(Number)));
      continue;
    }
    const path = element.match(/^<path d="([^"]+)"(?: transform="translate\(([-\d.]+)[ ,]+([-\d.]+)\)")?\s*\/>$/);
    // A translate of a hundredth of a unit or less (Carbon's `laptop`
    // nudges its screen by .005) moves nothing at the sizes we draw, so
    // it is dropped; anything larger would move the outline and stops us.
    const shifted = path && [path[2], path[3]].some((v) => v !== undefined && Math.abs(Number(v)) > 0.01);
    if (!path || shifted) {
      throw new Error(`${name}: only plain <path d> is drawn, found ${element}`);
    }
    // One space for each run of whitespace, so the strings stay short.
    out.push(path[1].replace(/\s+/g, " ").trim());
  }
  if (out.length === 0) {
    throw new Error(`${name}: no paths`);
  }
  return out;
}

function rust(icons) {
  const lines = [
    `//! IBM Carbon's outlines (\`@carbon/icons\` ${VERSION}, Apache-2.0, see`,
    "//! `assets/carbon/`): the SVG path data of each 32-unit icon, filled",
    "//! with the nonzero rule. Written by `scripts/gen_carbon_icons.mjs`; do",
    "//! not edit by hand.",
    "",
  ];
  for (const { constant, name, data } of icons) {
    lines.push(`/// Carbon's \`${name}\`.`);
    lines.push(`pub(super) const ${constant}: &[&str] = &[`);
    for (const d of data) {
      lines.push(`    ${JSON.stringify(d)},`);
    }
    lines.push("];");
  }
  return `${lines.join("\n")}\n`;
}

const icons = [];
for (const [constant, name] of ICONS) {
  const svg = await fetchText(`${PACKAGE}/svg/32/${name}.svg`);
  icons.push({ constant, name, data: paths(name, svg) });
}
const out = join(CRATE, "src/icon/carbon.rs");
writeFileSync(out, rust(icons));
// rustfmt decides which short lists sit on one line, as CI checks.
execFileSync("rustfmt", ["--edition", "2021", out]);
mkdirSync(join(CRATE, "assets/carbon"), { recursive: true });
writeFileSync(join(CRATE, "assets/carbon/LICENSE"), await fetchText(`${PACKAGE}/LICENSE`));
const bytes = icons.reduce((sum, icon) => sum + icon.data.join("").length, 0);
console.log(`${icons.length} icons, ${bytes} bytes of path data`);
