//! [`Selector`]s and the interaction [`State`]s they match.

/// An interaction state a style rule can match, as a CSS pseudo-class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Hover,
    Pressed,
    Focused,
    Disabled,
    Selected,
    /// A fold, menu or popup that is open
    Open,
    /// Something that just worked, as a copy button that copied
    Done,
}

impl State {
    /// Every state.
    pub const ALL: [Self; 7] = [
        Self::Hover,
        Self::Pressed,
        Self::Focused,
        Self::Disabled,
        Self::Selected,
        Self::Open,
        Self::Done,
    ];

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A set of [`State`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct StateSet(u8);

impl StateSet {
    /// No state.
    pub const EMPTY: Self = Self(0);

    /// The set holding `state` alone.
    #[must_use]
    pub const fn of(state: State) -> Self {
        Self(state.bit())
    }

    /// `self` with `state` too.
    #[must_use]
    pub const fn with(self, state: State) -> Self {
        Self(self.0 | state.bit())
    }

    /// `self` with `state` when `on`, without it otherwise.
    #[must_use]
    pub const fn set(self, state: State, on: bool) -> Self {
        if on {
            Self(self.0 | state.bit())
        } else {
            Self(self.0 & !state.bit())
        }
    }

    /// Whether it holds `state`.
    #[must_use]
    pub const fn contains(self, state: State) -> bool {
        self.0 & state.bit() != 0
    }

    /// Whether it holds every state of `other`.
    #[must_use]
    pub const fn contains_all(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Every state of both.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// How many states it holds.
    #[must_use]
    pub const fn len(self) -> u32 {
        self.0.count_ones()
    }

    /// Whether it holds none.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Its states, in [`State::ALL`]'s order.
    pub fn iter(self) -> impl Iterator<Item = State> {
        State::ALL.into_iter().filter(move |s| self.contains(*s))
    }
}

impl From<State> for StateSet {
    fn from(state: State) -> Self {
        Self::of(state)
    }
}

/// Which nodes a rule applies to: those with its class, every variant it
/// names and every state it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selector {
    class: &'static str,
    variants: Vec<&'static str>,
    states: StateSet,
}

impl Selector {
    /// Nodes of class `class`.
    #[must_use]
    pub const fn class(class: &'static str) -> Self {
        Self {
            class,
            variants: Vec::new(),
            states: StateSet::EMPTY,
        }
    }

    /// Only those with variant `variant` too.
    #[must_use]
    pub fn variant(mut self, variant: &'static str) -> Self {
        self.variants.push(variant);
        self
    }

    /// Only those in `state` too.
    #[must_use]
    pub const fn on(mut self, state: State) -> Self {
        self.states = self.states.with(state);
        self
    }

    /// Its class.
    #[must_use]
    pub const fn class_name(&self) -> &'static str {
        self.class
    }

    /// Whether a node of `classes`, `variants` and `states` matches.
    #[must_use]
    pub fn matches(
        &self,
        classes: &[&'static str],
        variants: &[&'static str],
        states: StateSet,
    ) -> bool {
        classes.contains(&self.class)
            && self.variants.iter().all(|v| variants.contains(v))
            && states.contains_all(self.states)
    }

    /// How specific it is: states named, then variants named, compared
    /// in that order. A class alone is the least specific, then a class
    /// with a variant, then with a state, then with both.
    #[must_use]
    pub fn specificity(&self) -> (u32, u32) {
        let variants = u32::try_from(self.variants.len()).unwrap_or(u32::MAX);
        (self.states.len(), variants)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selector_matches_nodes_with_all_it_names() {
        let s = Selector::class("button").variant("large").on(State::Hover);
        let hover = StateSet::of(State::Hover).with(State::Focused);
        assert!(s.matches(&["button"], &["large", "x"], hover));
        assert!(!s.matches(&["button"], &["large"], StateSet::EMPTY));
        assert!(!s.matches(&["button"], &[], hover));
        assert!(!s.matches(&["row"], &["large"], hover));
    }

    #[test]
    fn specificity_orders_class_variant_state_both() {
        let class = Selector::class("b").specificity();
        let variant = Selector::class("b").variant("v").specificity();
        let state = Selector::class("b").on(State::Hover).specificity();
        let both = Selector::class("b")
            .variant("v")
            .on(State::Hover)
            .specificity();
        assert!(class < variant && variant < state && state < both);
    }

    #[test]
    fn state_sets_hold_what_was_put_in() {
        let set = StateSet::EMPTY.with(State::Open).set(State::Done, true);
        assert_eq!(set.iter().collect::<Vec<_>>(), [State::Open, State::Done]);
        assert!(!set.set(State::Open, false).contains(State::Open));
        assert_eq!(set.len(), 2);
    }
}
