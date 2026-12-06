//! The files left to move onto zui, each with the batch that moves it
//! (`repos/zui/docs/design.md` §7): 4 panel chrome, 5 primitives, 6
//! side views, 7 lists, 8 menus and modals, 9 popups and cards, 10 the
//! chat, 11 the close-out (the popup's scrollbar thumb). The list only
//! shrinks.

pub const LEFT: &[(&str, u8)] = &[
    ("crates/surface/aura-desktop/src/paint/menu_card.rs", 8),
    ("crates/ui/aura-ui-terminal/src/renderer/mention_menu.rs", 8),
    (
        "crates/ui/aura-ui-terminal/src/renderer/modals/context.rs",
        8,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/modals/image.rs", 8),
    ("crates/ui/aura-ui-terminal/src/renderer/slash_menu.rs", 8),
    ("crates/ui/aura-ui-widgets/src/components/menu/look.rs", 8),
    ("crates/ui/aura-ui-widgets/src/components/menu/mod.rs", 8),
    (
        "crates/ui/aura-ui-widgets/src/components/modal/backdrop.rs",
        8,
    ),
    ("crates/ui/aura-ui-widgets/src/components/modal/mod.rs", 8),
    ("crates/ui/aura-ui-widgets/src/components/popup.rs", 11),
];
