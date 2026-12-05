use super::{graph_with, split_places};
use crate::app::swarm::graph::layout::{
    junction, GraphLayout, DOWN, GAP_X, LEFT, MIN_BOX_W, RIGHT, SLOT_ROWS, UP,
};
use crate::app::swarm::graph::model::{
    Machine, MachineKind, Slot, SlotFill, SlotState, SwarmGraph,
};

/// A graph of `count` machines of one slot each, joined by `edges`.
fn bare(count: usize, edges: &[(usize, usize)]) -> SwarmGraph {
    let slot = Slot {
        fill: SlotFill::Empty,
        code: String::new(),
        who: String::new(),
        state: SlotState::Empty,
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
fn two_parents_get_lanes_of_their_own_and_a_back_edge_no_wire() {
    let layout = GraphLayout::new(&bare(4, &[(0, 2), (1, 3)]), 120);
    assert_eq!(layout.layers, [vec![0, 1], vec![2, 3]]);
    let lane = |at: usize| layout.wires[at].points[1].1;
    assert_ne!(lane(0), lane(1));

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
