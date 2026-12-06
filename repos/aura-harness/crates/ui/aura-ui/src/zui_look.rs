//! The design system's tokens as zui takes them, and the icons by the
//! names zui components give them.
//!
//! zui (`repos/zui`) styles every component from tokens. The sizes here
//! are in grid cells, as [`crate::design`]'s are; a front end that draws
//! pixels sets its own lengths over them, and every front end sets its
//! colours from its theme. The motion is [`crate::design::FOLD_MOTION`],
//! so a zui component folds, slides and fades as every fold of the app
//! does.

use crate::design::{
    COPIED_FLASH, FOLD, FOLD_MOTION, ICON_COLUMNS, ICON_GAP, MENU_MIN_WIDTH, ROW_INSET,
};
use crate::icon::Icon;
use std::time::Duration;
use zui::style::token::{
    DURATION_COPIED, DURATION_FOLD, DURATION_TOOLTIP_DELAY, EASING_STANDARD, RADIUS_BUTTON,
    RADIUS_CARD, SIZE_ICON, SIZE_ICON_BUTTON, SIZE_INPUT, SIZE_MENU_MIN_WIDTH, SIZE_ROW, SPACE_M,
    SPACE_S, SPACE_XS,
};
use zui::style::{TokenValue, Tokens};

/// How long a hover waits before a tooltip shows: four folds.
pub const TOOLTIP_DELAY: Duration = FOLD.saturating_mul(4);

/// `cells` as a zui length.
fn cells(cells: usize) -> TokenValue {
    TokenValue::Length(f32::from(u16::try_from(cells).unwrap_or(u16::MAX)))
}

/// The design system's sizes, in cells, and its motion.
#[must_use]
pub fn tokens() -> Tokens {
    Tokens::new()
        .with(SPACE_XS, cells(0))
        .with(SPACE_S, cells(ROW_INSET))
        .with(SPACE_M, cells(ROW_INSET + ICON_GAP))
        .with(SIZE_ICON, cells(ICON_COLUMNS))
        .with(SIZE_ICON_BUTTON, cells(ICON_COLUMNS))
        .with(SIZE_ROW, cells(1))
        .with(SIZE_INPUT, cells(1))
        // The inside's least columns and the frame's two.
        .with(SIZE_MENU_MIN_WIDTH, cells(MENU_MIN_WIDTH + 2))
        .with(RADIUS_BUTTON, cells(0))
        .with(RADIUS_CARD, cells(0))
        .with(DURATION_FOLD, TokenValue::Duration(FOLD_MOTION.duration))
        .with(EASING_STANDARD, TokenValue::Easing(FOLD_MOTION.easing))
        .with(DURATION_COPIED, TokenValue::Duration(COPIED_FLASH))
        .with(DURATION_TOOLTIP_DELAY, TokenValue::Duration(TOOLTIP_DELAY))
}

/// The name a zui node gives `icon`: its variant's name in kebab case,
/// `fold-open` for [`Icon::FoldOpen`].
#[must_use]
pub fn icon_name(icon: Icon) -> String {
    let debug = format!("{icon:?}");
    let mut name = String::with_capacity(debug.len() + 2);
    for (i, c) in debug.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            name.push('-');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

/// [`icon_name`] kept for the life of the program, as a zui node takes
/// an icon's name: every icon's is made once, the first time one is asked.
#[must_use]
pub fn icon_key(icon: Icon) -> &'static str {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| Icon::ALL.into_iter().map(icon_name).collect());
    Icon::ALL
        .iter()
        .position(|known| *known == icon)
        .and_then(|at| names.get(at))
        .map_or("", String::as_str)
}

/// The icon a zui node names, if it is one of the app's.
#[must_use]
pub fn icon_named(name: &str) -> Option<Icon> {
    Icon::ALL.into_iter().find(|icon| icon_key(*icon) == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zui::style::token;

    #[test]
    fn icons_go_by_their_kebab_names_both_ways() {
        assert_eq!(icon_name(Icon::FoldOpen), "fold-open");
        assert_eq!(icon_named("fold-closed"), Some(Icon::FoldClosed));
        assert_eq!(icon_named("close"), Some(Icon::Close));
        assert_eq!(icon_named("no-such-icon"), None);
        for icon in Icon::ALL {
            assert_eq!(icon_named(&icon_name(icon)), Some(icon));
            assert_eq!(icon_key(icon), icon_name(icon));
        }
    }

    #[test]
    fn zui_moves_on_the_fold() {
        let tokens = tokens();
        assert_eq!(
            tokens.get(token::DURATION_FOLD),
            Some(&TokenValue::Duration(FOLD))
        );
        let spec = zui::MotionSpec::from_theme(
            &zui::Theme::new("t", tokens, zui::StyleSheet::new()),
            token::DURATION_FOLD,
            token::EASING_STANDARD,
        );
        assert_eq!(spec, FOLD_MOTION);
        let t0 = std::time::Instant::now();
        let fold = zui::motion::Transition::new(0.0_f32, 1.0, t0, FOLD_MOTION);
        for step in 0..=10_u32 {
            let since = FOLD.mul_f32(f32::from(u16::try_from(step).unwrap_or(0)) / 10.0);
            let fraction = since.as_secs_f32() / FOLD.as_secs_f32();
            let zui = spec.easing.apply(fraction);
            assert!((zui - fold.progress(t0 + since)).abs() < 1e-6);
        }
    }
}
