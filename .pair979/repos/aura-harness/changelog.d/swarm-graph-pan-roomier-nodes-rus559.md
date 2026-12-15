### SWARM graph: pans like the GRAPH canvas, roomier nodes

##### Changed

- The channel's SWARM Graph now pans exactly as the GRAPH tab's canvas does, through the same code. The wheel pans 3 rows a notch and 8 columns sideways (Shift, or a tilting wheel), whether or not the graph fits the panel, and the view goes wherever it is taken, past the graph's edges, until the Graph is shown again. On the desktop the window works it as it works GRAPH's canvas (`App::pointer_canvas`): a drag pans it by the pixel from anywhere, a slot opens only on a press and release that did not move, and the wheel and a touchpad pan it on both axes. "drag or scroll to pan" now always shows over the Graph.
- Its nodes are roomier and read in full: every box is as wide as the widest words of any box ask (36 to 64 columns), whatever the panel's width, and the graph pans instead of cutting them. A slot shows its code and agent on one line, its state on the next, then what it does (`← from · task`, the merge's progress, the queue's state, why the target is broken), wrapped to at most four lines. A blank line parts two slots, and the layers re-flow so the wires and arrows still line up.
- Icons in the Graph keep the list rows' room before their words: a box's laptop, cloud or branch mark and a slot's dot or spinner sit in the two-column icon column with a one-column gap after it, and the desktop centres a one-column dot across that column as it does in the lists.

##### Fixed

- The Graph did not pan when it fit the panel (its view was clamped to the graph every frame), panned sideways almost never, and on the desktop a touchpad panned it about 18 times the finger's travel and dropped sideways swipes, while a drag that started on a slot opened it instead of panning.
