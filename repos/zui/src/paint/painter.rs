//! Painting a laid-out tree into a [`DisplayList`].

use super::{DisplayList, Item, Layer};
use crate::component::{Content, Key};
use crate::geom::{Point, Rect};
use crate::layout::{shown_text, LaidOut};
use std::collections::HashMap;

/// Where painting is: the clip in screen space and the layers' offset.
#[derive(Debug, Clone, Copy)]
struct Context {
    clip: Option<Rect>,
    offset: Point,
}

/// Paint `laid` into a display list, with every keyed node's rectangle
/// on screen (moved by its layers' offsets).
#[must_use]
pub fn paint(laid: &LaidOut<'_>) -> (DisplayList, HashMap<Key, Rect>) {
    let mut list = DisplayList::default();
    let mut bounds = HashMap::new();
    let context = Context {
        clip: None,
        offset: Point::default(),
    };
    paint_node(laid, context, &mut list, &mut bounds);
    (list, bounds)
}

fn paint_node(
    laid: &LaidOut<'_>,
    mut cx: Context,
    list: &mut DisplayList,
    bounds: &mut HashMap<Key, Rect>,
) {
    let node = laid.node;
    let anim = node.animated;
    let opacity = laid.style.opacity * anim.opacity.clamp(0.0, 1.0);
    let layered =
        opacity < 1.0 || anim.offset != Point::default() || (anim.scale - 1.0).abs() > f32::EPSILON;
    if layered {
        list.items.push(Item::PushLayer(Layer {
            opacity,
            offset: anim.offset,
            scale: anim.scale,
            origin: laid.rect.center(),
        }));
        cx.offset = cx.offset.offset(anim.offset);
    }
    paint_box(laid, list);
    if let Some(key) = &node.key {
        bounds.insert(key.clone(), laid.rect.translate(cx.offset));
    }
    paint_hit(laid, cx, list);
    let clipped = node.clip || anim.reveal.is_some();
    if clipped {
        list.items.push(Item::PushClip(laid.rect));
        let here = laid.rect.translate(cx.offset);
        cx.clip = Some(
            cx.clip
                .map_or(Some(here), |c| c.intersect(here))
                .unwrap_or_default(),
        );
    }
    for child in &laid.children {
        paint_node(child, cx, list, bounds);
    }
    if clipped {
        list.items.push(Item::PopClip);
    }
    if layered {
        list.items.push(Item::PopLayer);
    }
}

/// The node's box and what it shows of its own.
fn paint_box(laid: &LaidOut<'_>, list: &mut DisplayList) {
    let style = &laid.style;
    if style.fill.is_some() || style.border.is_some() || style.shadow.is_some() {
        list.items.push(Item::Rect {
            rect: laid.rect,
            fill: style.fill,
            border: style.border,
            radius: style.radius,
            shadow: style.shadow,
        });
    }
    let inner = laid.rect.inset(style.padding);
    match &laid.node.content {
        Content::Box => {}
        Content::Text(text) => list.items.push(Item::Text {
            rect: inner,
            text: shown_text(text, &style.type_style).into_owned(),
            style: style.type_style,
            align: style.text_align,
            color: style.text,
        }),
        Content::Icon(name) => list.items.push(Item::Icon {
            rect: inner,
            name,
            color: style.text,
        }),
        Content::Image(id) => list.items.push(Item::Image {
            rect: inner,
            id: *id,
        }),
        Content::Rich(runs) => list.items.push(Item::Runs {
            rect: inner,
            runs: runs.clone(),
            style: style.type_style,
            align: style.text_align,
            color: style.text,
        }),
    }
}

/// The node's hit region, moved and cut as it shows on screen.
fn paint_hit(laid: &LaidOut<'_>, cx: Context, list: &mut DisplayList) {
    let (Some(cursor), Some(key)) = (laid.node.hit, &laid.node.key) else {
        return;
    };
    let here = laid.rect.translate(cx.offset);
    let shown = match cx.clip {
        Some(clip) => here.intersect(clip),
        None => Some(here),
    };
    if let Some(rect) = shown {
        list.items.push(Item::Hit {
            rect,
            key: key.clone(),
            cursor,
        });
    }
}
