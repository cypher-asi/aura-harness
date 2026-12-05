### Hovering a queued message no longer moves its text

##### Fixed

- In the desktop app (and the terminal), hovering a queued message too long for its row no longer re-cuts it shorter to make room for `→ Send Now  ✎  ✕`, which made its end jump under the pointer. The message is now always cut to the room beside the actions, so the actions appear in columns kept blank at rest. A long message shows about 20 fewer columns when not hovered.
- A to-do or queue row lit under the pointer goes back to rest when the pointer moves on into the desktop app's chat or out of the window. Before, it stayed lit until the pointer came back to the drawer.
- Desktop tests now compare where every glyph of a hovered row is painted, at display scales 1, 1.25, 1.5 and 2, for every kind of to-do and queue row. No to-do row moves any glyph.
