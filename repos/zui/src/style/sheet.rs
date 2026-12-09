//! [`StyleSheet`]: rules, each a [`Selector`] and the [`Declarations`]
//! it sets.

use super::decl::Declarations;
use super::selector::{Selector, StateSet};

/// One rule: what it applies to and what it sets.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub selector: Selector,
    pub declarations: Declarations,
}

/// Rules in the order they were added; a later rule wins a tie of
/// specificity.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StyleSheet {
    rules: Vec<Rule>,
}

impl StyleSheet {
    /// No rules.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `self` with a rule setting `declarations` on `selector`.
    #[must_use]
    pub fn rule(mut self, selector: Selector, declarations: Declarations) -> Self {
        self.push(selector, declarations);
        self
    }

    /// Add a rule.
    pub fn push(&mut self, selector: Selector, declarations: Declarations) {
        self.rules.push(Rule {
            selector,
            declarations,
        });
    }

    /// Every rule of `other`, after `self`'s.
    pub fn extend(&mut self, other: &Self) {
        self.rules.extend(other.rules.iter().cloned());
    }

    /// Its rules, in order.
    #[must_use]
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The declarations that apply to a node of `classes`, `variants` and
    /// `states`, laid over each other by the cascade: least specific
    /// first, and in sheet order within a specificity.
    #[must_use]
    pub fn cascade(
        &self,
        classes: &[&'static str],
        variants: &[&'static str],
        states: StateSet,
    ) -> Declarations {
        let mut matching: Vec<(usize, &Rule)> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.selector.matches(classes, variants, states))
            .collect();
        matching.sort_by_key(|(index, rule)| (rule.selector.specificity(), *index));
        let mut out = Declarations::new();
        for (_, rule) in matching {
            out.merge(&rule.declarations);
        }
        out
    }
}
