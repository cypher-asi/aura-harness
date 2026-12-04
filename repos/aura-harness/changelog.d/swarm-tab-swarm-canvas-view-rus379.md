### One shared canvas component under the GRAPH tab

##### Changed

- The GRAPH tab's canvas is now a shared component, ready for the channel SWARM tab. A `Viewport` (`aura-ui-terminal` `canvas/viewport.rs`) keeps the pan, the zoom, where the canvas was drawn and its clip. The desktop's `CanvasPen` (`aura-desktop` `canvas/pen.rs`) draws the cells, text, wires and boxes. The window's pointer pans, zooms, clicks and hovers whichever canvas is in front through `App::hosted_canvas`. The graph looks and behaves as before, and a pinned hash of its drawn quads checks that.
