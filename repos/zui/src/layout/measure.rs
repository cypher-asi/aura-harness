//! Hug sizes, bottom up: what each node's content, children, padding and
//! gaps add up to, or its style's fixed size.

use super::{content_size, Styled, TextMeasure};
use crate::component::{Direction, Sizing};
use crate::geom::Size;

/// Measure `styled` and every node under it, setting each one's `hug`.
pub(super) fn hug(styled: &mut Styled<'_>, measure: &dyn TextMeasure) {
    for child in &mut styled.children {
        hug(child, measure);
    }
    let inside = children_size(styled).max_of(content_size(styled.node, &styled.style, measure));
    let padding = styled.style.padding;
    let mut size = Size::new(
        inside.w + padding.horizontal(),
        inside.h + padding.vertical(),
    );
    if let Some(width) = styled.style.width {
        size.w = width;
    }
    styled.natural_w = size.w;
    if let Some(least) = styled.style.min_width {
        size.w = size.w.max(least);
    }
    if let Some(height) = styled.style.height {
        size.h = height;
    }
    styled.hug = size;
}

/// The room a child takes along each axis in its parent's hug: its hug
/// size, after `reveal`; a `Share` of an unknown parent takes none.
pub(super) fn outer(child: &Styled<'_>) -> Size {
    let reveal = child
        .node
        .animated
        .reveal
        .map_or(1.0, |r| r.clamp(0.0, 1.0));
    let along = |sizing: Sizing, hug: f32| match sizing {
        Sizing::Share(_) => 0.0,
        Sizing::Hug | Sizing::Fill(_) => hug,
    };
    Size::new(
        along(child.node.width, child.hug.w),
        along(child.node.height, child.hug.h) * reveal,
    )
}

fn children_size(styled: &Styled<'_>) -> Size {
    let sizes: Vec<Size> = in_flow(styled).map(outer).collect();
    let gaps = styled.style.gap * gap_count(sizes.len());
    match styled.node.direction {
        Direction::Row => Size::new(
            sizes.iter().map(|s| s.w).sum::<f32>() + gaps,
            sizes.iter().map(|s| s.h).fold(0.0, f32::max),
        ),
        Direction::Column => Size::new(
            sizes.iter().map(|s| s.w).fold(0.0, f32::max),
            sizes.iter().map(|s| s.h).sum::<f32>() + gaps,
        ),
        Direction::Stack => sizes.iter().fold(Size::default(), |a, s| a.max_of(*s)),
    }
}

/// The children of `styled` in its flow: all but those placed.
pub(super) fn in_flow<'s, 'a>(styled: &'s Styled<'a>) -> impl Iterator<Item = &'s Styled<'a>> {
    styled
        .children
        .iter()
        .filter(|child| child.node.placed.is_none())
}

/// How many gaps `children` children have between them.
pub(super) fn gap_count(children: usize) -> f32 {
    let gaps = u16::try_from(children.saturating_sub(1)).unwrap_or(u16::MAX);
    f32::from(gaps)
}

trait MaxOf {
    fn max_of(self, other: Self) -> Self;
}

impl MaxOf for Size {
    fn max_of(self, other: Self) -> Self {
        Self::new(self.w.max(other.w), self.h.max(other.h))
    }
}
