//! A menu: a column of items, each a label with optional shortcut text,
//! some disabled. Up and Down move the highlight over the enabled items,
//! wrapping at the ends; the pointer highlights the item it is over.
//! Enter or a click chooses an item; Escape dismisses the menu. Its
//! owner forwards it keys while it is open. Its look comes from the
//! `menu` rules.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS, ITEM, SHORTCUT};

use crate::behavior::Interaction;
use crate::event::KeyCode;
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// One item of a menu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MenuItem {
    /// Its words
    pub label: String,
    /// The keys that do the same, shown after the label, such as `Ctrl+C`
    pub shortcut: Option<String>,
    /// Whether it can't be chosen now
    pub disabled: bool,
}

impl MenuItem {
    /// An enabled item with the words `label` and no shortcut.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    /// `self` showing the shortcut `shortcut`.
    #[must_use]
    pub fn shortcut(self, shortcut: impl Into<String>) -> Self {
        Self {
            shortcut: Some(shortcut.into()),
            ..self
        }
    }

    /// `self` disabled when `disabled`.
    #[must_use]
    pub fn disabled(self, disabled: bool) -> Self {
        Self { disabled, ..self }
    }
}

/// What a menu shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MenuProps {
    /// The menu's key; each item is keyed under it
    pub key: Key,
    /// Its items, top to bottom
    pub items: Vec<MenuItem>,
}

impl MenuProps {
    /// A menu keyed `key` of `items`.
    #[must_use]
    pub fn new(key: impl Into<Key>, items: Vec<MenuItem>) -> Self {
        Self {
            key: key.into(),
            items,
        }
    }

    /// The key of item `index`: `<menu key>/<index>`.
    #[must_use]
    pub fn item_key(&self, index: usize) -> Key {
        self.key.child(index)
    }

    /// Whether item `index` exists and can be chosen.
    fn enabled(&self, index: usize) -> bool {
        self.items.get(index).is_some_and(|item| !item.disabled)
    }
}

impl Keyed for MenuProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a menu remembers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MenuState {
    /// The item highlighted, which Enter chooses; always an enabled one
    pub highlighted: Option<usize>,
    /// Each item's hover, press and disabled
    pub items: Vec<Interaction>,
}

/// What a menu tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuMessage {
    /// Item `index` was chosen
    Chose(usize),
    /// It was dismissed with nothing chosen
    Dismissed,
}

/// The menu component.
pub struct Menu;

impl Component for Menu {
    type Props = MenuProps;
    type State = MenuState;
    type Message = MenuMessage;

    /// Keys move the highlight, choose or dismiss; any other event is
    /// forwarded to each item at its bounds in `cx`'s frame
    /// ([`Cx::child`]).
    fn update(
        props: &MenuProps,
        state: &mut MenuState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<MenuMessage> {
        sync(props, state);
        match event {
            Event::Key(key) if !key.modifiers.any() => keyed(props, state, key.code),
            Event::Key(_) => None,
            _ => pointed(props, state, event, cx),
        }
    }

    fn view(props: &MenuProps, state: &MenuState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

/// One interaction an item, each disabled as its item is, and no
/// highlight on an item gone or disabled.
fn sync(props: &MenuProps, state: &mut MenuState) {
    state
        .items
        .resize(props.items.len(), Interaction::default());
    for (interaction, item) in state.items.iter_mut().zip(&props.items) {
        interaction.set_disabled(item.disabled);
    }
    state.highlighted = state.highlighted.filter(|&index| props.enabled(index));
}

/// What `code` does: Up and Down move, Enter chooses, Escape dismisses.
fn keyed(props: &MenuProps, state: &mut MenuState, code: KeyCode) -> Option<MenuMessage> {
    match code {
        KeyCode::Up | KeyCode::Down => {
            let next = step(props, state.highlighted, code == KeyCode::Down);
            state.highlighted = next.or(state.highlighted);
            None
        }
        KeyCode::Enter => state.highlighted.map(MenuMessage::Chose),
        KeyCode::Escape => Some(MenuMessage::Dismissed),
        _ => None,
    }
}

/// The next enabled item after `from` (`forward`) or before it, round
/// the ends; from no item, the first or the last. `None` when every item
/// is disabled.
fn step(props: &MenuProps, from: Option<usize>, forward: bool) -> Option<usize> {
    let count = props.items.len();
    let last = count.checked_sub(1)?;
    let start = match from {
        Some(index) => index.min(last),
        None if forward => last,
        None => 0,
    };
    (1..=count)
        .map(|by| {
            if forward {
                (start + by) % count
            } else {
                (start + count - by) % count
            }
        })
        .find(|&index| props.enabled(index))
}

/// Each item fed `event` at its last bounds; the hovered one
/// highlighted, the clicked one chosen.
fn pointed(
    props: &MenuProps,
    state: &mut MenuState,
    event: &Event,
    cx: &Cx<'_>,
) -> Option<MenuMessage> {
    let mut chosen = None;
    for (index, item) in state.items.iter_mut().enumerate() {
        let bounds = cx.child(&props.item_key(index)).bounds;
        if item.handle(event, bounds).is_some() {
            chosen = Some(index);
        }
    }
    if let Some(hovered) = state.items.iter().position(Interaction::is_hovered) {
        state.highlighted = Some(hovered);
    }
    chosen.map(MenuMessage::Chose)
}
