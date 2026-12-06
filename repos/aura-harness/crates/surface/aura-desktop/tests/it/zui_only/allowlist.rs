//! The files left to move onto zui, each with the batch that moves it
//! (`repos/zui/docs/design.md` §7): 4 panel chrome, 5 primitives, 6
//! side views, 7 lists, 8 menus and modals, 9 popups and cards, 10 the
//! chat. The list only shrinks.

pub const LEFT: &[(&str, u8)] = &[
    ("crates/surface/aura-desktop/src/canvas/card.rs", 6),
    ("crates/surface/aura-desktop/src/canvas/pen.rs", 6),
    ("crates/surface/aura-desktop/src/canvas/workflow/mod.rs", 6),
    ("crates/surface/aura-desktop/src/canvas/workflow/node.rs", 6),
    ("crates/surface/aura-desktop/src/chat/block.rs", 10),
    ("crates/surface/aura-desktop/src/chat/code.rs", 10),
    ("crates/surface/aura-desktop/src/chat/fold.rs", 10),
    ("crates/surface/aura-desktop/src/chat/header/avatar.rs", 10),
    ("crates/surface/aura-desktop/src/chat/hover.rs", 10),
    ("crates/surface/aura-desktop/src/chat/input.rs", 10),
    ("crates/surface/aura-desktop/src/chat/paint/marks.rs", 10),
    ("crates/surface/aura-desktop/src/chat/select/light.rs", 10),
    ("crates/surface/aura-desktop/src/context.rs", 9),
    ("crates/surface/aura-desktop/src/paint/bands.rs", 7),
    ("crates/surface/aura-desktop/src/paint/bands/pinned.rs", 7),
    ("crates/surface/aura-desktop/src/paint/brush/buttons.rs", 5),
    ("crates/surface/aura-desktop/src/paint/brush/glyphs.rs", 5),
    ("crates/surface/aura-desktop/src/paint/brush/mod.rs", 5),
    ("crates/surface/aura-desktop/src/paint/cursor.rs", 10),
    ("crates/surface/aura-desktop/src/paint/menu_card.rs", 8),
    ("crates/surface/aura-desktop/src/paint/notice.rs", 10),
    ("crates/surface/aura-desktop/src/paint/overlay.rs", 9),
    ("crates/surface/aura-desktop/src/paint/panels.rs", 7),
    ("crates/surface/aura-desktop/src/paint/text_slide.rs", 10),
    ("crates/surface/aura-desktop/src/shell/pointer/turn.rs", 7),
    ("crates/ui/aura-ui-terminal/src/app/host_chat.rs", 10),
    ("crates/ui/aura-ui-terminal/src/app/list_bands.rs", 7),
    ("crates/ui/aura-ui-terminal/src/app/panel_input.rs", 10),
    ("crates/ui/aura-ui-terminal/src/app/selection.rs", 10),
    ("crates/ui/aura-ui-terminal/src/canvas/term.rs", 6),
    ("crates/ui/aura-ui-terminal/src/canvas/viewport.rs", 6),
    (
        "crates/ui/aura-ui-terminal/src/renderer/bench_panel/mod.rs",
        6,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/benchmarks/mod.rs",
        6,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/channel_queue/in_flight.rs",
        7,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/avatars.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/copies.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/links.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/mod.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/prose.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/rows.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/chat_panel/waiting.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/context_indicator.rs",
        9,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/detail/mod.rs", 7),
    ("crates/ui/aura-ui-terminal/src/renderer/flow/mod.rs", 6),
    ("crates/ui/aura-ui-terminal/src/renderer/flow_minimap.rs", 6),
    (
        "crates/ui/aura-ui-terminal/src/renderer/flow_timeline.rs",
        6,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/graph.rs", 6),
    ("crates/ui/aura-ui-terminal/src/renderer/host_tab/mod.rs", 6),
    ("crates/ui/aura-ui-terminal/src/renderer/hud/mod.rs", 9),
    ("crates/ui/aura-ui-terminal/src/renderer/hud/notice.rs", 9),
    ("crates/ui/aura-ui-terminal/src/renderer/images.rs", 9),
    ("crates/ui/aura-ui-terminal/src/renderer/input/draw.rs", 10),
    (
        "crates/ui/aura-ui-terminal/src/renderer/input/native.rs",
        10,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/input/ring.rs", 10),
    (
        "crates/ui/aura-ui-terminal/src/renderer/list_drawer/mod.rs",
        7,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/mention_menu.rs", 8),
    (
        "crates/ui/aura-ui-terminal/src/renderer/modals/context.rs",
        8,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/modals/image.rs", 8),
    ("crates/ui/aura-ui-terminal/src/renderer/plan_doc/mod.rs", 6),
    (
        "crates/ui/aura-ui-terminal/src/renderer/queue_panel/mod.rs",
        7,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/repo_tab/strip.rs",
        6,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/run_log/mod.rs", 6),
    ("crates/ui/aura-ui-terminal/src/renderer/side_list.rs", 7),
    ("crates/ui/aura-ui-terminal/src/renderer/slash_menu.rs", 8),
    ("crates/ui/aura-ui-terminal/src/renderer/swarm/pen.rs", 9),
    ("crates/ui/aura-ui-terminal/src/renderer/swarm/strip.rs", 9),
    (
        "crates/ui/aura-ui-terminal/src/renderer/todo_drawer/mod.rs",
        7,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/todo_drawer/rows/fit.rs",
        7,
    ),
    ("crates/ui/aura-ui-terminal/src/renderer/workflow.rs", 6),
    (
        "crates/ui/aura-ui-terminal/src/renderer/workflow_canvas.rs",
        6,
    ),
    (
        "crates/ui/aura-ui-terminal/src/renderer/workflow_run_bar.rs",
        6,
    ),
    ("crates/ui/aura-ui-widgets/src/components/diff.rs", 10),
    ("crates/ui/aura-ui-widgets/src/components/input.rs", 10),
    ("crates/ui/aura-ui-widgets/src/components/menu/look.rs", 8),
    (
        "crates/ui/aura-ui-widgets/src/components/message/render.rs",
        10,
    ),
    (
        "crates/ui/aura-ui-widgets/src/components/modal/backdrop.rs",
        8,
    ),
    ("crates/ui/aura-ui-widgets/src/components/popup.rs", 9),
    ("crates/ui/aura-ui-widgets/src/components/tool_card.rs", 10),
];
