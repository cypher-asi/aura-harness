use super::*;
use crate::style::State;

/// The cascade as it is defined: every matching rule, sorted by
/// specificity and then the order added, laid over each other.
fn by_definition(
    sheet: &StyleSheet,
    classes: &[&'static str],
    variants: &[&'static str],
    states: StateSet,
) -> Declarations {
    let mut matching: Vec<(usize, &Rule)> = sheet
        .rules()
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

/// Rules over two classes, added out of specificity order, each setting
/// the opacity to its own number so the winner shows.
fn sheet() -> StyleSheet {
    let d = |n: u8| Declarations::new().opacity(f32::from(n) / 100.0);
    let mut sheet = StyleSheet::new()
        .rule(Selector::class("a").on(State::Hover), d(1))
        .rule(Selector::class("a").variant("v"), d(2))
        .rule(Selector::class("b"), d(3))
        .rule(Selector::class("a"), d(4))
        .rule(Selector::class("a").variant("v").on(State::Hover), d(5));
    sheet.extend(
        &StyleSheet::new()
            .rule(Selector::class("a").on(State::Hover), d(6))
            .rule(Selector::class("b").variant("v"), d(7))
            .rule(Selector::class("a"), d(8)),
    );
    sheet
}

#[test]
fn the_cascade_is_the_same_as_sorting_every_match() {
    let sheet = sheet();
    let hover = StateSet::of(State::Hover);
    let classes: [&[&'static str]; 5] = [&[], &["a"], &["b"], &["a", "b"], &["c"]];
    let variants: [&[&'static str]; 2] = [&[], &["v"]];
    for classes in classes {
        for variants in variants {
            for states in [StateSet::EMPTY, hover] {
                assert_eq!(
                    sheet.cascade(classes, variants, states),
                    by_definition(&sheet, classes, variants, states),
                    "{classes:?} {variants:?} {states:?}"
                );
            }
        }
    }
}

#[test]
fn a_later_rule_wins_a_tie_and_a_more_specific_one_wins_regardless() {
    let sheet = sheet();
    let rest = sheet.cascade(&["a"], &[], StateSet::EMPTY);
    assert_eq!(rest.opacity, Some(0.08), "the later class rule");
    let hover = sheet.cascade(&["a"], &["v"], StateSet::of(State::Hover));
    assert_eq!(hover.opacity, Some(0.05), "class, variant and state");
}

#[test]
fn rules_keep_the_order_they_were_added() {
    let order: Vec<&str> = sheet()
        .rules()
        .iter()
        .map(|rule| rule.selector.class_name())
        .collect();
    assert_eq!(order, ["a", "a", "b", "a", "a", "a", "b", "a"]);
}
