# Desktop overview

The desktop app's title bar reads `AURA  1  2  3  ⊞  +`: the numbered
desktops (tabs), the overview box, and `+`, which adds a desktop. The
overview box zooms the window out to a row of every desktop, as GNOME's
Activities view shows its workspaces. The code is
`crates/surface/aura-desktop/src/shell/overview/`. The box is drawn and
hit-tested with the rest of the bar in `tab_bar.rs` and
`tab_bar/quads.rs`.

## What it does

- **Opening.** Press the overview box. Over 350 ms, eased in and out,
  the desktop shrinks from the whole window into its slot in the row,
  and the other desktops come in from the sides, shrinking with it and
  fading in, over the backdrop. That is the zoom. While the overview is
  open the box is filled, as the front tab is.
- **The row.** One thumbnail per desktop, in tab order, centred under
  the tab bar, each with its number under it, then a narrower `+` card.
  The desktop in front is drawn 1.4 times the size of the others
  (`FRONT_SCALE`), with no outline, and its number is in the page's
  ink. Every slot is centred on one middle line, a gap from the next,
  so the others sit either side of it without overlapping. The one
  under the pointer gets a muted outline. When the row doesn't fit it
  scrolls to keep the front desktop in view.
- **Switching.** The selection is the tab in front, so the tab bar's
  number follows it.
  - Left/Up and Right/Down step one desktop. Home and End go to the
    first and last. They stop at the ends and don't wrap.
  - The wheel steps one desktop per notch, on whichever axis moved more.
    Pushing the content left or down goes to the next desktop.
  - A touchpad swipe steps one desktop per swipe: 120 px (times the
    display scale), then the rest of the swipe is let go by for 250 ms.
  - Dragging the row steps one desktop for each slot's width it is
    pulled. Pulling left brings the desktops on the right.
  - Clicking a numbered tab or using a shortcut (Ctrl+Tab, Alt+digit)
    switches too, and the large size follows.

  All of these leave the overview open, and the large size glides to
  the new desktop over 150 ms: the two desktops trade size, so the row
  stays put.
- **Leaving.** A click on a thumbnail, or a digit 1 to 9, switches to
  that desktop and closes the overview. Esc, Enter, the box again, or a
  click on the backdrop close it on the desktop in front. Closing runs
  the opening in reverse, over the same 350 ms on the same curve: the
  desktop picked grows out of the slot it is drawn in back to the whole
  window, the row holding still around it. Closing while it still
  opens, or opening while it still closes, turns round from where it
  got to rather than jumping.
- **Adding.** The `+` card closes the overview and opens the folder
  picker in the desktop, as `+` in the bar does. The bar's `+` also
  closes the overview first.
- **Keys.** While the overview is open, no key reaches the hidden
  desktop. Chords (Ctrl, Super, Alt) still work as the window's
  shortcuts. One that opens the folder picker closes the overview.

## How it stays fast

The window draws one list of quads a frame (`scene.rs`), and the GPU
reads the atlas texel for pixel, never filtered (`quad.wgsl`). At rest,
each thumbnail is a small picture kept in the atlas and drawn as one
`Fill::Image` quad. While the overview opens or closes, the desktops are
scaled by the GPU instead (see **The zoom** below).

- **The zoom** (`scene/zoom.rs`, `quad.wgsl`, `raster/zoom.rs`,
  `shell/overview/compose.rs`). A scene can mark up to two runs of its
  quads as zooms: laid out in one rectangle, drawn into another, cut to
  a clip. The quads aren't changed. The zoom is 48 bytes of the frame's
  uniform, so the GPU still draws the frame in one instanced call.
  - Zoom 0 is the desktop in front as last painted: its page and its
    quads, scaled from the whole area to where it is now and cut there.
  - Zoom 1 is the row (thumbnails, placeholders, numbers, the `+` card),
    scaled around the front slot so the slot is exactly where the
    desktop is. The front desktop's own thumbnail is left out.
  - The hover outline and the tab bar are drawn unscaled on top.
  - At rest the zooms are free, and the front's glide uses them: the
    two desktops it is between are at sizes no thumbnail is kept at, so
    each is its thumbnail scaled into its slot on a zoom of its own.
  - A zoomed quad covers each pixel by how much of it the scaled quad
    overlaps, so lines thinner than a pixel fade rather than flicker.
    Its texels are averaged over the pixel's footprint when shrunk (up
    to 4 × 4 reads) and read between the four nearest when grown.
  - The CPU rasterizer paints zooms the same way, so drawing without a
    GPU and the tests' snapshots agree with the GPU (within 2 levels).
  - A frame of the zoom only copies the live desktop's quads, as before,
    and moves two rectangles. Nothing is laid out, shaped or shrunk.
    About 23 of 2,371 quads differ from the frame before (the faded
    row), so the GPU is sent only those instances.
- **Making a thumbnail** (`thumb.rs`). A frame's quads are shrunk on the
  CPU, never rasterized at full size.
  - A solid quad blends by how much of each thumbnail pixel it covers.
  - A glyph or drawn shape blends its color by the mean coverage of its
    atlas slot, which is cached per slot.
  - An image is sampled at the middle of each thumbnail pixel.
  - The tab bar is cropped off.
- **The desktop in front** is shrunk from the frame the window painted
  anyway, twice: to the large size it is drawn at and to the size of a
  desktop behind, so it has a picture to shrink to when another comes in
  front. That happens when the overview opens, when the front desktop
  or the size changes, and otherwise at most every 100 ms while it
  changes. There is one large thumbnail at a time: the next desktop in
  front writes over it in place.
- **A desktop behind** is rendered and painted offscreen (`shot.rs`),
  with a painter and panel chrome of the overview's own so the front
  desktop's caches stay as they are.
  - Shots wait until the open animation has finished, and run one
    desktop a frame.
  - A desktop is shot when it has no thumbnail at this size, or when
    its UI changed (`App::redraw_pending`) and it was last shot a second
    ago.
  - Until a desktop's first shot, a card with its number shows in its
    place.
- **The atlas** (`cache.rs`). Each thumbnail gets an atlas slot once
  (`Atlas::image`). Later updates write over it in place
  (`Atlas::rewrite`), so only its rows are sent to the GPU again and it
  never fills the atlas. If the atlas starts over, every thumbnail is
  stored again from its kept pixels.
  - Thumbnails behind the front are at most 28% of the window wide, the
    front's 1.4 times that, and never wider than the atlas.
  - If a size's thumbnails can't fit together, they are refused and
    show as placeholders rather than thrash the atlas.
- **Frames.**
  - While open, the hidden desktop is rendered again only when it
    changes, as without the overview.
  - An overview at rest asks for no frames.
  - The cursor's blink is off while it shows.
  - Frames of the motion itself only compose quads: the live desktop's
    quads as painted, the row's and the tab bar, with the two zooms
    moved. The row is laid out again only when the window, the desktops
    or the front's glide change, and its ids, layers and labels reuse
    the room of the frame before.

## Measured frame cost

These were measured before the outline was removed and the front
desktop drawn larger, with the zoom 150 ms long; a zoom now has about
twice the frames, each costing what it did.

`cargo test --release -p aura-desktop -- --ignored --nocapture timings_overview`
(`shell/bench/overview.rs`) uses four desktops, each with a turn of tool
calls and a reply. It measures, on the CPU side of a frame (the quads;
the GPU draws them in one instanced call):

Before (the veil) and after (the zoom), each the range of three runs:

| Frame | Mean before | Worst before | Mean after | Worst after |
|---|---|---|---|---|
| Opening (the first frame repaints and shrinks the front) | 0.55–0.67 ms | 2.9–3.1 ms | 0.60–0.72 ms | 3.0–3.2 ms |
| Settling (one desktop behind rendered offscreen and shrunk) | 0.71–0.92 ms | 1.5–1.6 ms | 0.88–0.94 ms | 1.5–1.6 ms |
| At rest (thumbnails, outlines, labels, bar) | 0.006–0.008 ms | 0.007–0.022 ms | 0.006 ms | 0.006–0.013 ms |
| Switching (the desktop brought forward rendered and shrunk, the outline gliding) | 0.40–0.42 ms | 1.3–1.8 ms | 0.39–0.42 ms | 1.3–1.6 ms |
| Closing | 0.39–0.63 ms | 0.9–1.3 ms | 0.43–0.50 ms | 1.2–1.5 ms |
| Any frame of opening or closing | 0.50–0.54 ms | 2.9–3.1 ms | 0.53–0.61 ms | 3.0–3.2 ms |
| A frame of opening or closing painted on the CPU (no GPU) | 1.7–2.4 ms | 4.3–6.9 ms | 3.2–3.8 ms | 9.0–11 ms |

These were measured on the build machine, a cloud VM with four cores
and no GPU. Every frame stays inside a 60 Hz frame's 16.7 ms, and the
GPU work is one instanced draw. In the middle of the zoom, 23 of 2,371
quads differ from the frame before (the row fading in), so only those
instances go up. The frames it starts and stops on swap the whole list,
as they did before. A thumbnail that changed uploads only its rows of
the atlas, about 0.9 MB for a 340 × 212 thumbnail.

Painting on the CPU costs more than it did, because each pixel of a
scaled desktop is covered and averaged rather than copied. That only
applies to frames drawn without a GPU. On the GPU the same work is a
few texel reads per pixel in the fragment shader.

## Decisions

- **One centred row, no large desktop under it.** A big live preview
  would need a picture wider than the 1024-pixel atlas on a HiDPI
  display. The row reads like the screenshot's strip and is cheap.
- **Scaling in the shader, only while it moves.** The zoom scales the
  quads already painted with two rectangles in the frame's uniform,
  rather than drawing the desktop into a texture and scaling that. It
  needs no texture the size of the window and no extra pass, and the
  instance buffer stays as it was from frame to frame. At rest the
  thumbnails take over, so an open overview costs what it did.
- **Fractions of a pixel.** The desktop's rectangle while zooming isn't
  snapped to whole pixels. Its edges are covered partly instead, so it
  shrinks smoothly rather than in steps of a pixel.
- **Selecting is switching.** Moving through the row brings each
  desktop forward at once, as GNOME does, so the bar, the session's
  focus and the thumbnails agree. The only cost is a render of each
  desktop passed.
- **The front stands out by size, not an outline.** The desktop in
  front is 1.4 times the others along each side: big enough to read as
  the one you are on at a glance, small enough that three or four
  desktops still fit a laptop's window without scrolling. The accent
  outline it had is gone.
- **The zoom's motion.** Opening and closing take 350 ms on cubic
  ease-in-out (`ZOOM_MOTION` in `shell/overview/mod.rs`), the same both
  ways. The whole window moves, so the fold's 150 ms ease-out felt
  abrupt: it covered most of the way in its first frames. 350 ms is
  about what an OS's overview takes, and easing in as well as out
  starts and lands the zoom gently.
- **The glide stays on the design system's motion.** Switching while
  open uses `FoldMotion`: 150 ms, cubic ease-out, which answers a key
  held down at once.
- **The row holds still while closing.** The desktop picked grows out
  of the slot it is drawn in; the large size isn't moved to it first,
  which would make the row jump as it starts to zoom in.
- **Backdrop.** `bg` mixed 60% toward `selection`, so thumbnails (on
  `bg`) stand out in every theme.
- **The box's glyph.** Four outlined squares drawn with quads, rather
  than a new Carbon icon in `aura-ui`.
- **Wheel direction.** Pushing the content left or down goes to the
  next desktop, the direction a list scrolls on.
