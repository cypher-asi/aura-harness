### Numbered tabs: only the tab in front has the accent border

##### Changed

- In the desktop's title bar, only the numbered tab in front now has the accent border along its bottom. It is exactly as thick as the border under a panel bar's shown channel tab, and both now come from one value (`shapes::icon::line_width`), so the two rows can't drift apart.
- A numbered tab with a working agent no longer gets a thick accent underline, which looked like the selected border (that was the second underline in the screenshot). It now shows a small round accent dot in the tab's top right corner, on the tab in front too.
