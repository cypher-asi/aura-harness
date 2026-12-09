//! [`StyleSheet`]: rules, each a [`Selector`] and the [`Declarations`]
//! it sets.
//!
//! The sheet keeps its rules in the order they were added, and beside
//! them the same rules in cascade order (by specificity, then the order
//! added), all of them and per class. Resolving a node then walks the
//! rules that can match it, already in the order they apply: no sort and
//! no allocation per node.

use super::decl::Declarations;
use super::selector::{Selector, StateSet};
use std::collections::HashMap;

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
    /// Every rule's index, in cascade order
    ranked: Vec<usize>,
    /// Each class's rules' indices, in cascade order
    by_class: HashMap<&'static str, Vec<usize>>,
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
        let index = self.rules.len();
        let specificity = selector.specificity();
        let class = selector.class_name();
        self.rules.push(Rule {
            selector,
            declarations,
        });
        // The new rule comes last of its specificity: after every rule
        // as specific or less, before every rule more specific.
        let rules = &self.rules;
        let rank = |ranked: &[usize]| {
            ranked.partition_point(|&i| {
                rules
                    .get(i)
                    .is_some_and(|rule| rule.selector.specificity() <= specificity)
            })
        };
        let at = rank(&self.ranked);
        self.ranked.insert(at, index);
        let of_class = self.by_class.entry(class).or_default();
        let at = rank(of_class);
        of_class.insert(at, index);
    }

    /// Every rule of `other`, after `self`'s.
    pub fn extend(&mut self, other: &Self) {
        self.rules.reserve(other.rules.len());
        for rule in &other.rules {
            self.push(rule.selector.clone(), rule.declarations.clone());
        }
    }

    /// Its rules, in the order they were added.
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
        // A node of one class (most nodes) can only match that class's
        // rules; a node of several walks them all, in the same order.
        let candidates: &[usize] = match classes {
            [] => &[],
            [class] => self.by_class.get(class).map_or(&[], Vec::as_slice),
            _ => &self.ranked,
        };
        let mut out = Declarations::new();
        let matching = candidates
            .iter()
            .filter_map(|&index| self.rules.get(index))
            .filter(|rule| rule.selector.matches(classes, variants, states));
        for rule in matching {
            out.merge(&rule.declarations);
        }
        out
    }
}

#[cfg(test)]
mod tests;
