//! The files left to move onto zui, each with the batch that moves it
//! (`repos/zui/docs/design.md` §7): 4 panel chrome, 5 primitives, 6
//! side views, 7 lists, 8 menus and modals, 9 popups and cards, 10 the
//! chat, 11 the close-out (the popup's scrollbar thumb). The list only
//! shrinks.

pub const LEFT: &[(&str, u8)] = &[
    ("crates/surface/aura-desktop/src/chat/attach/mod.rs", 10),
    ("crates/surface/aura-desktop/src/chat/block.rs", 10),
    ("crates/surface/aura-desktop/src/chat/code.rs", 10),
    ("crates/surface/aura-desktop/src/chat/fold.rs", 10),
    ("crates/surface/aura-desktop/src/chat/header/avatar.rs", 10),
    ("crates/surface/aura-desktop/src/chat/hover.rs", 10),
    ("crates/surface/aura-desktop/src/chat/input.rs", 10),
    ("crates/surface/aura-desktop/src/chat/paint/marks.rs", 10),
    ("crates/surface/aura-desktop/src/chat/plan_card/mod.rs", 10),
    ("crates/surface/aura-desktop/src/chat/select/light.rs", 10),
    ("crates/surface/aura-desktop/src/paint/cursor.rs", 10),
    ("crates/surface/aura-desktop/src/paint/menu_card.rs", 8),
    ("crates/surface/aura-desktop/src/paint/notice.rs", 10),
    ("crates/surface/aura-desktop/src/paint/text_slide.rs", 10),
    ("crates/ui/aura-ui-terminal/src/app/host_chat.rs", 10),
    ("crates/ui/aura-ui-terminal/src/app/panel_input.rs", 10),
    ("crates/ui/aura-ui-terminal/src/app/selection.rs", 10),
    (
        "crates/ui/aura-ui-terminal/src/renderer/channel_welcome/mod.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/avatars.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/below.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/copies.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/links.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/mod.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/prose.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/rows.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/waiting.rs",
        10,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/input/draw.rs", 10),
    (
        "crates/ui/aura-ui-terminal/src/renderer/input/native.rs",
        10,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/input/ring.rs", 10),
    ("crates/ui/aura-ui-terminal/src/renderer/mention_menu.rs", 8),
    (
        "crates/ui/aura-ui-terminal/src/renderer/modals/context.rs",
        8,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/modals/image.rs", 8),
    ("crates/ui/aura-ui-terminal/src/renderer/slash_menu.rs", 8),
    ("crates/ui/aura-ui-widgets/src/components/diff.rs", 10),
    ("crates/ui/aura-ui-widgets/src/components/input.rs", 10),
    ("crates/ui/aura-ui-widgets/src/components/menu/look.rs", 8),
    ("crates/ui/aura-ui-widgets/src/components/menu/mod.rs", 8),
    (
        "crates/ui/aura-ui-widgets/src/components/message/render.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-widgets/src/components/modal/backdrop.rs",
        8,
    ),
    ("crates/ui/aura-ui-widgets/src/components/modal/mod.rs", 8),
    ("crates/ui/aura-ui-widgets/src/components/popup.rs", 11),
    ("crates/ui/aura-ui-widgets/src/components/tool_card.rs", 10),
];
