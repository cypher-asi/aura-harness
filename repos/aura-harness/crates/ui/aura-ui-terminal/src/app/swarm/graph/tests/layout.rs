use super::{graph_with, piped, runner, split_places};
use crate::app::swarm::graph::layout::{
    junction, GraphLayout, DOWN, GAP_X, LEFT, MIN_BOX_W, RIGHT, SLOT_ROWS, UP,
};
use crate::app::swarm::graph::model::{
    Machine, MachineKind, Slot, SlotFill, SlotState, SwarmGraph,
};
use crate::app::swarm::tree::tests::entry;
use crate::events::{
    InstancePlace, InstanceState, MergeEntryView, MergeQueueView, MergeStateView, TreeAtView,
    TreePlaceView,
};

/// A graph of `count` machines of one slot each, joined by `edges`.
fn bare(count: usize, edges: &[(usize, usize)]) -> SwarmGraph {
    let slot = Slot {
        fill: SlotFill::Empty,
        code: String::new(),
        who: String::new(),
        state: SlotState::Empty,
        word: None,
        depth: 0,
        parent_code: None,
    };
    let machines = (0..count)
        .map(|at| Machine {
            kind: MachineKind::Cloud,
            key: format!("m{at}"),
            name: format!("m{at}"),
            status: None,
            slots: vec![slot.clone()],
        })
        .collect();
    SwarmGraph {
        machines,
        edges: edges.to_vec(),
    }
}

#[test]
fn the_coordinators_machine_is_on_top_and_its_members_machines_under_it() {
    let graph = graph_with(&split_places(), None);
    let layout = GraphLayout::new(&graph, 80);
    assert_eq!(layout.layers, [vec![0], vec![1, 2]]);
    let (top, left, right) = (layout.boxes[0], layout.boxes[1], layout.boxes[2]);
    assert!(
        top.bottom() < left.y && top.bottom() < right.y,
        "a layer down"
    );
    assert!(
        left.right() + GAP_X <= right.x,
        "no overlap: {left:?} {right:?}"
    );
    for (machine, rect) in graph.machines.iter().zip(&layout.boxes) {
        let slots = u16::try_from(machine.slots.len()).unwrap();
        assert_eq!(rect.height, 2 + SLOT_ROWS * slots, "{}", machine.name);
    }
    let slots: usize = graph.machines.iter().map(|m| m.slots.len()).sum();
    assert_eq!(layout.slots.len(), slots);
}

#[test]
fn every_wire_leaves_its_parents_bottom_border_and_ends_over_its_child() {
    let graph = graph_with(&split_places(), None);
    let layout = GraphLayout::new(&graph, 80);
    assert_eq!(layout.wires.len(), 2);
    for wire in &layout.wires {
        let (from, to) = (layout.boxes[wire.from], layout.boxes[wire.to]);
        let (&start, &end) = (wire.points.first().unwrap(), wire.points.last().unwrap());
        assert_eq!(start.1, from.bottom() - 1, "on the border");
        assert!((from.x..from.right()).contains(&start.0));
        assert_eq!(end.1, to.y - 1, "right above the child");
        assert!((to.x..to.right()).contains(&end.0));
        let straight = wire
            .points
            .windows(2)
            .all(|p| p[0].0 == p[1].0 || p[0].1 == p[1].1);
        assert!(straight, "right angles: {:?}", wire.points);
    }
}

#[test]
fn wires_that_would_cross_get_lanes_of_their_own_and_a_back_edge_no_wire() {
    let lane = |layout: &GraphLayout, at: usize| layout.wires[at].points[1].1;
    // 0 over 2 and 1 over 3: each wire straight down, clear of the other.
    let layout = GraphLayout::new(&bare(4, &[(0, 2), (1, 3)]), 120);
    assert_eq!(layout.layers, [vec![0, 1], vec![2, 3]]);
    assert_eq!(lane(&layout, 0), lane(&layout, 1), "side by side");
    // 0 to both and 1 to the first: 1's wire would run along 0's.
    let layout = GraphLayout::new(&bare(4, &[(0, 2), (0, 3), (1, 2)]), 120);
    assert_eq!(layout.wires.len(), 3);
    assert_ne!(lane(&layout, 0), lane(&layout, 2));
    // Both to the same box: one lane into it.
    let layout = GraphLayout::new(&bare(3, &[(0, 2), (1, 2)]), 120);
    assert_eq!(layout.layers, [vec![0, 1], vec![2]]);
    assert_eq!(lane(&layout, 0), lane(&layout, 1), "joined");

    let layout = GraphLayout::new(&bare(2, &[(0, 1), (1, 0)]), 120);
    assert_eq!(
        layout.layers,
        [vec![0], vec![1]],
        "a cycle starts at the first"
    );
    assert_eq!(layout.wires.len(), 1, "only 0 to 1");
    assert_eq!((layout.wires[0].from, layout.wires[0].to), (0, 1));
}

#[test]
fn a_narrow_panel_keeps_boxes_readable_and_the_size_covers_them() {
    let layout = GraphLayout::new(&bare(4, &[(0, 1), (0, 2), (0, 3)]), 30);
    assert!(layout.boxes.iter().all(|rect| rect.width == MIN_BOX_W));
    let (width, height) = layout.size;
    assert!(width > 30, "wider than the panel: it pans");
    for rect in &layout.boxes {
        assert!(rect.right() <= width && rect.bottom() <= height, "{rect:?}");
    }
    let wide = GraphLayout::new(&bare(1, &[]), 300);
    assert_eq!(wide.boxes[0].width, super::super::layout::MAX_BOX_W);
    assert_eq!(wide.size.0, 300, "centred in the panel");
}

#[test]
fn wires_meet_in_the_box_character_joining_them() {
    let cases = [
        (UP | DOWN, '│'),
        (LEFT | RIGHT, '─'),
        (DOWN, '│'),
        (UP | RIGHT, '└'),
        (UP | LEFT, '┘'),
        (DOWN | RIGHT, '┌'),
        (DOWN | LEFT, '┐'),
        (UP | DOWN | RIGHT, '├'),
        (UP | DOWN | LEFT, '┤'),
        (LEFT | RIGHT | DOWN, '┬'),
        (LEFT | RIGHT | UP, '┴'),
        (UP | DOWN | LEFT | RIGHT, '┼'),
    ];
    for (bits, want) in cases {
        assert_eq!(junction(bits), want, "{bits:04b}");
    }
    let layout = GraphLayout::new(&bare(3, &[(0, 1), (0, 2)]), 80);
    let cells = layout.wire_cells();
    let lane = layout.wires[0].points[1];
    assert_eq!(
        junction(cells[&lane]),
        '┴',
        "the parent's wire splits both ways"
    );
}

/// The test channel split over three machines, its queue's tree of two
/// leaves holding `r1`'s entry and `r2`'s, with `r3`'s at the root.
fn tree_graph() -> SwarmGraph {
    let placed = |id: &str, agent: &str, state, leaf, at| MergeEntryView {
        place: Some(TreePlaceView {
            leaf: Some(leaf),
            at,
        }),
        ..entry(id, agent, state)
    };
    let queue = MergeQueueView {
        target: "main".into(),
        leaves: 2,
        entries: vec![
            placed("q3", "r3", MergeStateView::Running, 1, TreeAtView::Root),
            placed("q2", "r2", MergeStateView::Queued, 1, TreeAtView::Passed),
            placed("q1", "r1", MergeStateView::Running, 0, TreeAtView::Checking),
        ],
        ..MergeQueueView::default()
    };
    let machine = "aura-queue-1".into();
    let cloud = runner(InstancePlace::Cloud { machine }, InstanceState::Running);
    piped(&split_places(), Some(cloud), &queue, &[])
}

#[test]
fn the_pipelines_bands_come_under_the_machines_in_their_order() {
    let graph = tree_graph();
    let names: Vec<&str> = graph.machines.iter().map(|m| m.name.as_str()).collect();
    let want = [
        "this computer",
        "aura-r1-0001",
        "cloud · R3",
        "aura/q1",
        "aura/q2",
        "aura/q3",
        "leaf 1",
        "leaf 2",
        "aura-queue-1",
        "main",
    ];
    assert_eq!(names, want);
    let layout = GraphLayout::new(&graph, 120);
    assert_eq!(
        layout.layers,
        [
            vec![0],
            vec![1, 2],
            // Each branch under its agent's machine; `r2` runs a layer up.
            vec![3, 5, 4],
            vec![6, 7],
            vec![8],
            vec![9],
        ]
    );
    for pair in layout.layers.windows(2) {
        let bottom = pair[0].iter().map(|&m| layout.boxes[m].bottom()).max();
        let top = pair[1].iter().map(|&m| layout.boxes[m].y).min();
        assert!(bottom < top, "{:?} over {:?}", pair[0], pair[1]);
    }
    let (width, height) = layout.size;
    for rect in &layout.boxes {
        assert!(rect.right() <= width && rect.bottom() <= height, "{rect:?}");
    }
    // With no tree, the leaves' band leaves no empty layer.
    let none = MergeQueueView {
        target: "main".into(),
        entries: vec![entry("q1", "r1", MergeStateView::Running)],
        ..MergeQueueView::default()
    };
    let graph = piped(&[], None, &none, &[]);
    let layout = GraphLayout::new(&graph, 120);
    assert_eq!(layout.layers, [vec![0], vec![1], vec![2], vec![3]]);
}

#[test]
fn an_edge_that_skips_layers_runs_down_a_gutter_right_of_every_box() {
    let graph = tree_graph();
    let layout = GraphLayout::new(&graph, 120);
    let wire = |from: usize, to: usize| {
        let found = layout.wires.iter().find(|w| (w.from, w.to) == (from, to));
        found.unwrap_or_else(|| panic!("no wire {from} to {to}"))
    };
    let right = layout.boxes.iter().map(|rect| rect.right()).max().unwrap();
    // `r2`, on this computer, to its branch two layers down; `r3`'s
    // branch, at the root, past the leaves.
    let gutters: Vec<u16> = [(0, 4), (5, 8)]
        .into_iter()
        .map(|(from, to)| {
            let points = &wire(from, to).points;
            assert_eq!(points.len(), 6, "out, down and back: {points:?}");
            let gutter = points[2].0;
            assert_eq!(points[3].0, gutter, "straight down it");
            assert!(gutter >= right, "right of every box: {gutter} < {right}");
            assert!(gutter < layout.size.0, "inside the canvas");
            let end = *points.last().unwrap();
            let below = layout.boxes[to];
            assert_eq!(end.1, below.y - 1, "right above the box it goes to");
            assert!((below.x..below.right()).contains(&end.0));
            gutter
        })
        .collect();
    assert_ne!(gutters[0], gutters[1], "a gutter each");
    assert_eq!(
        wire(3, 6).points.len(),
        4,
        "a branch to its leaf, a layer down"
    );
    assert_eq!(
        wire(6, 8).points[1].1,
        wire(7, 8).points[1].1,
        "both leaves along one lane into the root"
    );
    assert_eq!(layout.wires.len(), graph.edges.len(), "every edge wired");
}

#[test]
fn no_wire_runs_through_a_box() {
    let layout = GraphLayout::new(&tree_graph(), 120);
    let starts: Vec<(u16, u16)> = (layout.wires.iter())
        .filter_map(|wire| wire.points.first().copied())
        .collect();
    for &(x, y) in layout.wire_cells().keys() {
        let inside = (layout.boxes.iter()).any(|rect| rect.contains((x, y).into()));
        assert!(
            !inside || starts.contains(&(x, y)),
            "a wire at {x},{y}, in a box and not where it leaves one"
        );
        assert!(x < layout.size.0 && y < layout.size.1, "{x},{y}");
    }
}
