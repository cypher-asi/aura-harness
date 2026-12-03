### A real input method check for the desktop chat

##### Added

- `scripts/ime_check/run.py` types Japanese and Chinese into `aura-desktop --demo` through real input methods: ibus and fcitx5 with Mozc and Pinyin, on Xvfb and headless sway. It runs against both the native chat panel and the grid chat. It takes screenshots and decides pass or fail per check from the sent text, the pixels and the Wayland protocol. `docs/desktop-native-chat-ime.md` has the first run's results, three bugs it found, and what is still unverified on Windows.
- In the demo session, `AURA_DESKTOP_DEMO_TRANSCRIPT=<file>` appends every message sent to that file, so outside checks can read exactly what reached the session.
