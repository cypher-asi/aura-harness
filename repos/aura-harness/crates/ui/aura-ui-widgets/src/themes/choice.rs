//! The theme a front end draws with: the user's [`Appearance`], and the
//! palette a run asked for on its command line (`--theme matrix`), which
//! holds until the user picks day or night.

use super::Theme;
use aura_ui::{Appearance, ThemeMode};

/// What a front end draws with, and how it changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    appearance: Appearance,
    /// A palette this run asked for by name, until the user picks a mode
    palette: Option<String>,
}

impl ThemeChoice {
    /// The choice for a run that read `saved` from the user's file and was
    /// asked for `request` (`--theme`): a mode word (`day`, `night`,
    /// `light`, `dark`, `cyber`) sets the mode for this run, any other
    /// name picks that palette. Neither is saved until the user changes
    /// something.
    #[must_use]
    pub fn new(saved: Appearance, request: Option<&str>) -> Self {
        let request = request.map(str::trim).filter(|name| !name.is_empty());
        let mode = request.and_then(|name| {
            ThemeMode::from_name(name).or_else(|| {
                name.eq_ignore_ascii_case("cyber")
                    .then_some(ThemeMode::Night)
            })
        });
        match (request, mode) {
            (Some(_), Some(mode)) => Self {
                appearance: Appearance { mode, ..saved },
                palette: None,
            },
            (Some(name), None) => Self {
                appearance: saved,
                palette: Some(name.to_ascii_lowercase()),
            },
            (None, _) => Self {
                appearance: saved,
                palette: None,
            },
        }
    }

    /// The appearance shown.
    #[must_use]
    pub const fn appearance(&self) -> Appearance {
        self.appearance
    }

    /// The theme to draw with.
    #[must_use]
    pub fn theme(&self) -> Theme {
        Theme::chosen(&self.appearance, self.palette.as_deref())
    }

    /// Show `to`, as the user chose it. Picking a mode gives up the
    /// palette the run asked for, so `/theme day` shows day even after
    /// `--theme matrix`; a change of borders keeps it.
    pub fn change(&mut self, to: Appearance) {
        if to.mode != self.appearance.mode {
            self.palette = None;
        }
        self.appearance = to;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Appearance = Appearance {
        mode: ThemeMode::Day,
        borders: aura_ui::PanelBorders::all(true),
        tab_style: aura_ui::TabStyle::Full,
        icon_font: false,
    };

    #[test]
    fn without_a_request_the_saved_appearance_rules() {
        let choice = ThemeChoice::new(DAY, None);
        assert_eq!(choice.appearance(), DAY);
        assert_eq!(choice.theme().name, "day");
        assert_eq!(ThemeChoice::new(DAY, Some("  ")).theme().name, "day");
    }

    #[test]
    fn a_mode_word_sets_the_mode_for_the_run() {
        for (word, mode) in [
            ("night", ThemeMode::Night),
            ("cyber", ThemeMode::Night),
            ("Dark", ThemeMode::Night),
            ("light", ThemeMode::Day),
        ] {
            let choice = ThemeChoice::new(DAY, Some(word));
            assert_eq!(choice.appearance().mode, mode, "{word}");
            assert!(choice.appearance().borders.all_on(), "{word}");
        }
    }

    #[test]
    fn a_palette_holds_until_the_user_picks_a_mode() {
        let mut choice = ThemeChoice::new(Appearance::default(), Some("Matrix"));
        assert_eq!(choice.theme().name, "matrix");

        choice.change(Appearance {
            borders: aura_ui::PanelBorders::all(true).with(aura_ui::BorderPanel::Main, false),
            ..choice.appearance()
        });
        let theme = choice.theme();
        assert_eq!(theme.name, "matrix", "borders keep the palette");
        assert!(!theme.panel_borders);
        assert!(theme.for_panel(aura_ui::BorderPanel::Left).panel_borders);

        choice.change(Appearance {
            mode: ThemeMode::Day,
            ..choice.appearance()
        });
        assert_eq!(choice.theme().name, "day");
    }
}
