# Desktop overview

The desktop app's title bar reads `AURA  1  2  3  ⊞  +`: the numbered
desktops (tabs), the overview box, and `+`, which adds a desktop. The
overview box zooms the window out to a row of every desktop, as GNOME's
Activities view shows its workspaces. The code is
`crates/surface/aura-desktop/src/shell/overview/`. The box is drawn and
hit-tested with the rest of the bar in `tab_bar.rs` and
`tab_bar/quads.rs`.

## What it does

- **Opening.** Press the overview box. Over 150 ms a backdrop fades in
  over the desktop, the thumbnails fade in, and the accent outline
  shrinks from the whole desktop to the front desktop's slot. That
  shrinking outline is the zoom. While the overview is open the box is
  filled, as the front tab is.
- **The row.** One thumbnail per desktop, in tab order, centred under
  the tab bar, each with its number under it, then a narrower `+` card.
  The desktop in front is outlined in the theme's accent and its number
  is in the page's ink. The one under the pointer gets a muted outline.
  When the row doesn't fit it scrolls to keep the front desktop in view.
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
    switches too, and the outline follows.

  All of these leave the overview open, and the outline glides to the
  new slot over 150 ms.
- **Leaving.** A click on a thumbnail, or a digit 1 to 9, switches to
  that desktop and closes the overview. Esc, Enter, the box again, or a
  click on the backdrop close it on the desktop in front. Closing runs
  the opening in reverse.
- **Adding.** The `+` card closes the overview and opens the folder
  picker in the desktop, as `+` in the bar does. The bar's `+` also
  closes the overview first.
- **Keys.** While the overview is open, no key reaches the hidden
  desktop. Chords (Ctrl, Super, Alt) still work as the window's
  shortcuts. One that opens the folder picker closes the overview.

## How it stays fast

The window draws one list of quads a frame (`scene.rs`), and the GPU
reads the atlas texel for pixel, never filtered (`quad.wgsl`). A live
desktop can't just be drawn scaled down. Instead, each thumbnail is a
small picture kept in the atlas and drawn as one `Fill::Image` quad.

- **Making a thumbnail** (`thumb.rs`). A frame's quads are shrunk on the
  CPU, never rasterized at full size.
  - A solid quad blends by how much of each thumbnail pixel it covers.
  - A glyph or drawn shape blends its color by the mean coverage of its
    atlas slot, which is cached per slot.
  - An image is sampled at the middle of each thumbnail pixel.
  - The tab bar is cropped off.
- **The desktop in front** is shrunk from the frame the window painted
  anyway. That happens when the overview opens, when the front desktop
  or the size changes, and otherwise at most every 100 ms while it
  changes.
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
  - Thumbnails are at most 28% of the window wide and never wider than
    the atlas.
  - If a size's thumbnails can't fit together, they are refused and
    show as placeholders rather than thrash the atlas.
- **Frames.**
  - While open, the hidden desktop is rendered again only when it
    changes, as without the overview.
  - An overview at rest asks for no frames.
  - The cursor's blink is off while it shows.
  - Frames of the motion itself only compose quads: the backdrop, a
    quad per thumbnail, outlines, labels and the tab bar, plus the live
    desktop's quads under the veil while it opens or closes.

## Measured frame cost

`cargo test --release -p aura-desktop -- --ignored --nocapture timings_overview`
(`shell/bench/overview.rs`) uses four desktops, each with a turn of tool
calls and a reply. It measures, on the CPU side of a frame (the quads;
the GPU draws them in one instanced call):

| Frame | Mean | Worst |
|---|---|---|
| Opening (live desktop under the veil; the first frame repaints and shrinks the front) | 0.59 ms | 3.5 ms |
| Settling (one desktop behind rendered offscreen and shrunk) | 0.77 ms | 1.8 ms |
| At rest (thumbnails, outlines, labels, bar) | 0.007 ms | 0.03 ms |
| Switching (the desktop brought forward rendered and shrunk, the outline gliding) | 0.41 ms | 1.8 ms |
| Closing | 0.47 ms | 1.0 ms |

These were measured on the build machine, a cloud VM with no GPU. Every
frame stays far inside a 60 Hz frame's 16.7 ms, and the GPU work is one
instanced draw. A thumbnail that changed uploads only its rows of the
atlas, about 0.9 MB for a 340 × 212 thumbnail.

## Decisions

- **One centred row, no large desktop under it.** A big live preview
  would need a picture wider than the 1024-pixel atlas on a HiDPI
  display, or a filtered texture path the renderer doesn't have. The
  row reads like the screenshot's strip and is cheap.
- **Selecting is switching.** Moving through the row brings each
  desktop forward at once, as GNOME does, so the bar, the session's
  focus and the thumbnails agree. The only cost is a render of each
  desktop passed.
- **The design system's motion.** Opening, closing and the glide all
  use `FoldMotion`: 150 ms, cubic ease-out.
- **Backdrop.** `bg` mixed 60% toward `selection`, so thumbnails (on
  `bg`) stand out in every theme.
- **The box's glyph.** Four outlined squares drawn with quads, rather
  than a new Carbon icon in `aura-ui`.
- **Wheel direction.** Pushing the content left or down goes to the
  next desktop, the direction a list scrolls on.
