//! The kit: the standard components, each in a folder of its own, the
//! default [`theme`] (the kit's tokens and every component's rules, a
//! neutral fallback) and the Aura theme ([`aura::theme`]), the AURA
//! app's look from its style guide.
//!
//! Every folder has the same files (`repos/zui/docs/design.md`, section
//! 4): `mod.rs` (props, state, messages and the `impl Component`),
//! `view.rs` (the pure view, or a specialisation's `decorate`), `style.rs`
//! (the class constants and `rules()`) and `tests.rs`; a helper named for
//! its concern may sit beside them (modal's `field.rs` and `update.rs`,
//! tabs' `accent.rs`, text_input's `line.rs`).

pub mod aura;
pub mod button;
pub mod collapsible;
pub mod copy_button;
pub mod divider;
pub mod form_panel;
pub mod icon_button;
pub mod list;
pub mod list_heading;
pub mod list_row;
pub mod menu;
pub mod modal;
pub mod panel;
pub mod popup;
pub mod tabs;
pub mod text_area;
pub mod text_input;
pub mod tooltip;

mod theme;

pub use button::{Button, ButtonMessage, ButtonProps, ButtonSize};
pub use collapsible::{Collapsible, CollapsibleMessage, CollapsibleProps, CollapsibleState};
pub use copy_button::{CopyButton, CopyButtonProps};
pub use divider::{Divider, DividerMessage, DividerOrientation, DividerProps, DividerState};
pub use form_panel::{Fact, FactTone, FormPanel, FormPanelProps};
pub use icon_button::{IconButton, IconButtonProps};
pub use list::{List, ListMessage, ListProps, ListState};
pub use list_heading::{ListHeading, ListHeadingMessage, ListHeadingProps, ListHeadingState};
pub use list_row::{ListRow, ListRowMessage, ListRowProps};
pub use menu::{Menu, MenuItem, MenuMessage, MenuProps, MenuState};
pub use modal::{FieldKind, Modal, ModalField, ModalFocus, ModalMessage, ModalProps, ModalState};
pub use panel::{Panel, PanelMessage, PanelProps, PanelState};
pub use popup::{Popup, PopupMessage, PopupProps, PopupState};
pub use tabs::{
    AccentSpan, Tabs, TabsAccent, TabsMessage, TabsProps, TabsState, ACCENT_MOTION, ACCENT_SWIPE,
};
pub use text_area::{
    Decorations, Edit, Hidden, Origin, Span, TextArea, TextAreaMessage, TextAreaProps,
    TextAreaState, Transaction, VisualRow, Widget,
};
pub use text_input::{TextInput, TextInputMessage, TextInputProps, TextInputState};
pub use tooltip::{Tooltip, TooltipProps};

pub use theme::{sheet, theme, tokens};

use crate::StyleSheet;

/// Every component's default rules, in the order the kit's sheet takes
/// them: bases before the components that specialise or compose them,
/// so their rules win ties.
pub const RULES: &[fn() -> StyleSheet] = &[
    button::rules,
    icon_button::rules,
    copy_button::rules,
    collapsible::rules,
    divider::rules,
    list_row::rules,
    list_heading::rules,
    list::rules,
    menu::rules,
    panel::rules,
    tabs::rules,
    popup::rules,
    tooltip::rules,
    text_input::rules,
    text_area::rules,
    modal::rules,
    form_panel::rules,
];
