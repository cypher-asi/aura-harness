//! The component model: logic with no renderer, and a component made by
//! specialising another.

use std::time::{Duration, Instant};
use zui::behavior::{Activated, Interaction};
use zui::component::{Cursor, Cx, Extended, Specialize, Specialized, ViewCx};
use zui::geom::{Point, Rect};
use zui::layout::MonoMeasure;
use zui::motion::{Flash, MotionSpec};
use zui::{render_component, Component, Event, Node, State, Theme};

/// A minimal button: a label that is clicked.
struct Clicker;

struct ClickerProps {
    label: String,
}

impl Component for Clicker {
    type Props = ClickerProps;
    type State = Interaction;
    type Message = Activated;

    fn update(
        _: &ClickerProps,
        state: &mut Interaction,
        event: &Event,
        cx: &Cx,
    ) -> Option<Activated> {
        state.handle(event, cx.bounds)
    }

    fn view(props: &ClickerProps, state: &Interaction, _: &ViewCx<'_>) -> Node {
        Node::row()
            .key("clicker")
            .class("clicker")
            .states(state.states())
            .hit(Cursor::Pointer)
            .child(Node::text(props.label.clone()))
    }
}

/// A clicker that shows `Done` for a while after it is clicked: its own
/// state is a flash; the label and the logic are the base's.
struct DoneSpec;

impl Specialize for DoneSpec {
    type Base = Clicker;
    type Props = String;
    type Extra = Option<Flash>;
    type Message = ();

    fn base_props(props: &String, extra: &Option<Flash>, now: Instant) -> ClickerProps {
        let done = extra.is_some_and(|flash| flash.is_on(now));
        ClickerProps {
            label: if done {
                "Done".to_string()
            } else {
                props.clone()
            },
        }
    }

    fn on_message(_: &String, extra: &mut Option<Flash>, _: Activated, cx: &Cx<'_>) -> Option<()> {
        let flash = extra.get_or_insert(Flash::new(Duration::from_secs(1), MotionSpec::INSTANT));
        flash.fire(cx.now);
        Some(())
    }

    fn decorate(_: &String, extra: &Option<Flash>, node: Node, cx: &ViewCx<'_>) -> Node {
        let done = extra.is_some_and(|flash| flash.is_on(cx.now));
        node.variant("done").state(State::Done, done)
    }
}

type DoneClicker = Specialized<DoneSpec>;

const BOUNDS: Rect = Rect::new(0.0, 0.0, 10.0, 1.0);

fn click(
    state: &mut <DoneClicker as Component>::State,
    props: &String,
    now: Instant,
) -> Option<()> {
    let theme = Theme::default();
    let cx = Cx::new(now, BOUNDS, &theme);
    let at = Point::new(1.0, 0.5);
    DoneClicker::update(props, state, &Event::press(at), &cx);
    DoneClicker::update(props, state, &Event::release(at), &cx)
}

#[test]
fn a_components_logic_runs_with_no_renderer() {
    let now = Instant::now();
    let props = ClickerProps { label: "Go".into() };
    let mut state = Interaction::default();
    let theme = Theme::default();
    let cx = Cx::new(now, BOUNDS, &theme);
    Clicker::update(
        &props,
        &mut state,
        &Event::PointerMove(Point::new(1.0, 0.5)),
        &cx,
    );
    let view = Clicker::view(&props, &state, &ViewCx::new(now, &theme));
    assert!(view.is(State::Hover));
    assert_eq!(view.classes, ["clicker"]);
}

#[test]
fn a_specialised_component_reuses_the_base_and_adds_its_own() {
    let now = Instant::now();
    let theme = Theme::default();
    let props = "Copy".to_string();
    let mut state = Extended::default();
    assert_eq!(click(&mut state, &props, now), Some(()));
    let view = DoneClicker::view(&props, &state, &ViewCx::new(now, &theme));
    assert!(view.is(State::Done));
    assert_eq!(view.variants, ["done"]);
    let label = view.children[0].content.clone();
    assert_eq!(label, zui::component::Content::Text("Done".into()));
    let later = DoneClicker::view(
        &props,
        &state,
        &ViewCx::new(now + Duration::from_secs(1), &theme),
    );
    assert!(!later.is(State::Done));
}

#[test]
fn a_component_renders_through_the_theme() {
    let now = Instant::now();
    let theme = Theme::default();
    let frame = render_component::<DoneClicker>(
        &"Copy".to_string(),
        &Extended::default(),
        &ViewCx::new(now, &theme),
        Rect::new(0.0, 0.0, 20.0, 1.0),
        &MonoMeasure::CELLS,
    );
    assert_eq!(frame.list.texts(), ["Copy"]);
    assert_eq!(
        frame.hit(Point::new(1.0, 0.5)).map(zui::Key::as_str),
        Some("clicker")
    );
}
