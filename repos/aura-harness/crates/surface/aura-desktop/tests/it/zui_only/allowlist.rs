//! The files left to move onto zui, each with the batch that moves it
//! (`repos/zui/docs/design.md` §7): 4 panel chrome, 5 primitives, 6
//! side views, 7 lists, 8 menus and modals, 9 popups and cards, 10 the
//! chat, 11 the close-out (the popup's and the dialog's scrollbar
//! thumbs). The list only shrinks.

pub const LEFT: &[(&str, u8)] = &[
    (
        "crates/ui/aura-ui-widgets/src/components/modal/scroll.rs",
        11,
    ),
    ("crates/ui/aura-ui-widgets/src/components/popup.rs", 11),
];
