//! A copy button: a [`Button`] that shows it copied for a while after
//! it is pressed (the theme's `duration.copied`), on a [`Flash`]. A
//! specialisation of [`Button`]: the base's logic and view, with a flash
//! of its own and the `done` state while it shows.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS};

use crate::component::{Specialize, Specialized};
use crate::kit::button::{Button, ButtonMessage, ButtonProps};
use crate::motion::{Flash, MotionSpec};
use crate::style::token::DURATION_COPIED;
use crate::{Cx, Key, Keyed, Node, ViewCx};
use std::time::{Duration, Instant};

/// The default time a copy shows, when the theme has no
/// `duration.copied`.
const COPIED: Duration = Duration::from_secs(2);

/// What a copy button shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CopyButtonProps {
    pub key: Key,
    /// Its words at rest, such as `Copy`; `None` for the icon alone
    pub label: Option<String>,
    /// Its words once it copied, such as `Copied`
    pub done_label: Option<String>,
    pub icon: &'static str,
    pub done_icon: &'static str,
}

impl Keyed for CopyButtonProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a copy button tells its owner: copy now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Copy;

/// How [`CopyButton`] specialises [`Button`].
pub struct CopyButtonSpec;

impl Specialize for CopyButtonSpec {
    type Base = Button;
    type Props = CopyButtonProps;
    type Extra = Option<Flash>;
    type Message = Copy;

    fn base_props(props: &CopyButtonProps, flash: &Option<Flash>, now: Instant) -> ButtonProps {
        let done = flash.is_some_and(|f| f.is_on(now));
        let (label, icon) = if done {
            (props.done_label.clone(), props.done_icon)
        } else {
            (props.label.clone(), props.icon)
        };
        ButtonProps {
            key: props.key.clone(),
            label,
            icon: Some(icon),
            ..ButtonProps::default()
        }
    }

    fn on_message(
        _: &CopyButtonProps,
        flash: &mut Option<Flash>,
        _: ButtonMessage,
        cx: &Cx<'_>,
    ) -> Option<Copy> {
        let hold = cx.duration(DURATION_COPIED, COPIED);
        let mut fired = Flash::new(hold, MotionSpec::INSTANT);
        fired.fire(cx.now);
        *flash = Some(fired);
        Some(Copy)
    }

    fn decorate(_: &CopyButtonProps, flash: &Option<Flash>, node: Node, cx: &ViewCx<'_>) -> Node {
        view::decorate(flash.as_ref(), node, cx)
    }
}

/// The copy button component.
pub type CopyButton = Specialized<CopyButtonSpec>;
