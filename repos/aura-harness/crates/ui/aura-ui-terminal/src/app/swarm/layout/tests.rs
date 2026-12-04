use super::super::model::tests::channel;
use super::super::model::{SwarmSources, ARCHIVED_SHOWN};
use super::*;

fn laid_out(active: usize, archived: usize) -> (SwarmModel, SwarmLayout) {
    let channel = channel(active, archived);
    let model = SwarmModel::build(&SwarmSources {
        channel: &channel,
        queue: None,
        tasks: &[],
        agent_of: &|_| None,
    });
    let layout = SwarmLayout::build(&model, &|_| HEAD_ROWS);
    (model, layout)
}

fn level_y(layout: &SwarmLayout, level: Level) -> u16 {
    layout
        .levels
        .iter()
        .find(|placed| placed.level == level)
        .map(|placed| placed.y)
        .expect("the level is placed")
}

#[test]
fn main_is_on_top_then_the_runner_then_active_then_archived() {
    let (_, layout) = laid_out(3, 2);
    let ys =
        [Level::Main, Level::Runner, Level::Active, Level::Archived].map(|l| level_y(&layout, l));
    assert!(ys.windows(2).all(|pair| pair[0] < pair[1]), "{ys:?}");
    for object in &layout.objects {
        assert_eq!(object.rect.y, level_y(&layout, object.level));
    }
}

#[test]
fn every_edge_joins_an_object_to_one_a_level_up_above_it() {
    let (_, layout) = laid_out(3, 4);
    let edges: Vec<(usize, usize)> = layout.edges().collect();
    assert_eq!(edges.len(), layout.objects.len() - 1, "all but main");
    for (child, parent) in edges {
        let (child, parent) = (&layout.objects[child], &layout.objects[parent]);
        assert_eq!(child.level.above(), Some(parent.level));
        assert!(parent.rect.bottom() < child.rect.y, "the parent is above");
    }
}

#[test]
fn levels_are_centred_across_the_widest_and_nothing_overlaps() {
    let (_, layout) = laid_out(1, ARCHIVED_SHOWN + 3);
    for (at, object) in layout.objects.iter().enumerate() {
        assert!(object.rect.right() <= layout.width && object.rect.bottom() <= layout.height);
        for other in &layout.objects[at + 1..] {
            assert!(!object.rect.overlaps(&other.rect), "{object:?} {other:?}");
        }
    }
    let middle = |level: Level| {
        let rects: Vec<CanvasRect> = layout
            .objects
            .iter()
            .filter(|object| object.level == level)
            .map(|object| object.rect)
            .collect();
        let left = rects.iter().map(|rect| rect.x).min().unwrap();
        let right = rects.iter().map(CanvasRect::right).max().unwrap();
        (left + right) / 2
    };
    let centre = middle(Level::Archived);
    for level in [Level::Main, Level::Runner, Level::Active] {
        assert!(middle(level).abs_diff(centre) <= 1, "{level:?}");
    }
}

#[test]
fn a_point_finds_the_object_it_is_on() {
    let (model, layout) = laid_out(1, 0);
    let main = layout.rect_of(&ObjectKey::Main).unwrap();
    let at = layout.object_at(f32::from(main.x) + 0.5, f32::from(main.y) + 1.5);
    assert_eq!(at.map(|at| &model.objects[at].key), Some(&ObjectKey::Main));
    assert_eq!(layout.object_at(0.5, 0.5), None);
    assert_eq!(layout.object_at(-1.0, 3.0), None);
}
