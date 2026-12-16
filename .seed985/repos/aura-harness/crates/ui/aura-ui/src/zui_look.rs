//! The icons by the names zui components give them, and the design
//! system's sizes checked against the Aura theme's.
//!
//! zui (`repos/zui`) styles every component from tokens. The app's are
//! the Aura theme's (`zui::kit::aura`): its sizes are in grid cells, as
//! [`crate::design`]'s are, and its motion is
//! [`crate::design::FOLD_MOTION`], so a zui component folds, slides and
//! fades as every fold of the app does. A front end that draws pixels
//! sets its own lengths over them.

use crate::icon::Icon;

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
    use crate::design::{
        COPIED_FLASH, FOLD, FOLD_MOTION, ICON_BUTTON_RADIUS, ICON_COLUMNS, ICON_GAP,
        MENU_MIN_WIDTH, ROW_INSET,
    };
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
        let theme = zui::kit::aura::theme();
        assert_eq!(
            theme.token::<std::time::Duration>(token::DURATION_FOLD),
            Some(FOLD)
        );
        let spec =
            zui::MotionSpec::from_theme(&theme, token::DURATION_FOLD, token::EASING_STANDARD);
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

    /// `cells` as a zui length.
    fn cells(cells: usize) -> Option<f32> {
        u16::try_from(cells).ok().map(f32::from)
    }

    #[test]
    fn the_aura_themes_cells_are_the_design_systems() {
        let theme = zui::kit::aura::theme();
        let length = |token| theme.token::<f32>(token);
        let sizes = [
            (token::SPACE_S, ROW_INSET),
            (token::SPACE_M, ROW_INSET + ICON_GAP),
            (token::SIZE_ICON, ICON_COLUMNS),
            (token::SIZE_ICON_BUTTON, ICON_COLUMNS),
            (token::SIZE_ROW, 1),
            (token::SIZE_INPUT, 1),
            // The inside's least columns and the frame's two.
            (token::SIZE_MENU_MIN_WIDTH, MENU_MIN_WIDTH + 2),
            (token::RADIUS_BUTTON, 0),
            (token::RADIUS_CARD, 0),
        ];
        for (token, columns) in sizes {
            assert_eq!(length(token), cells(columns), "{}", token.name());
        }
        let duration = |token| theme.token::<std::time::Duration>(token);
        assert_eq!(duration(token::DURATION_COPIED), Some(COPIED_FLASH));
        assert_eq!(
            duration(token::DURATION_TOOLTIP_DELAY),
            Some(FOLD.saturating_mul(4)),
            "a tooltip waits four folds"
        );
        let radius = f32::from(ICON_BUTTON_RADIUS);
        assert!((radius - zui::kit::aura::RADIUS).abs() < f32::EPSILON);
    }
}
