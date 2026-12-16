use super::*;

fn model(tabs: usize, title: &str, width: f32) -> Model {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    Model {
        items: (1..=tabs)
            .map(|number| Item {
                label: number.to_string(),
                busy: false,
            })
            .collect(),
        front: 0,
        title: title.to_string(),
        x: 9.0,
        width,
        metrics: Metrics::new(14.0),
        palette,
        overview: false,
    }
}

fn middle(rect: Rectangle) -> Point {
    Point::new(rect.center_x(), rect.center_y())
}

fn end(rect: Rectangle) -> f32 {
    rect.x + rect.width
}

#[test]
fn boxes_follow_each_other_and_the_title_takes_the_rest() {
    let model = model(3, "AURA-HARNESS", 1300.0);
    let layout = Layout::of(&model);
    assert_eq!(layout.tabs.len(), 3);
    for pair in layout.tabs.windows(2) {
        assert!(pair[1].x > end(pair[0]));
        assert!((pair[1].width - pair[0].width).abs() < f32::EPSILON);
    }
    let last = layout.tabs[2];
    assert!(layout.plus.x > end(last));
    let title = layout.title.clone().expect("room for a title");
    assert!(title.rect.x > end(layout.plus));
    assert!(
        end(title.rect) < layout.side_toggle.x,
        "the title's room runs to the hamburger"
    );
    assert!(end(layout.side_toggle) < layout.controls[0].x);
    for pair in layout.controls.windows(2) {
        assert!(pair[1].x > end(pair[0]));
    }
    assert_eq!(CONTROLS, [Hit::Minimize, Hit::Maximize, Hit::Power]);
    let power = layout.controls[2];
    assert!(
        power.x > end(layout.controls[1]),
        "the power box is right of maximize"
    );
    assert!(
        (end(power) - (model.x + model.width)).abs() <= 1.0,
        "the power box ends the bar: no gap where the close box was"
    );
    assert_eq!(title.text, "AURA-HARNESS");
    let bottom = layout.plus.y + layout.plus.height;
    assert!((bottom - height(&model.metrics)).abs() < f32::EPSILON);
}

#[test]
fn aura_comes_first_on_the_grids_left_edge_and_the_tabs_after_it() {
    let model = model(3, "AURA-HARNESS", 1300.0);
    let layout = Layout::of(&model);
    assert!((layout.brand.x - model.x).abs() <= 0.5);
    assert!((layout.brand.y - layout.plus.center_y()).abs() < f32::EPSILON);
    let brand_end = layout.brand.x + BRAND.width() as f32 * unit(&model.metrics);
    assert!(layout.tabs[0].x > brand_end, "{layout:?}");
}

#[test]
fn the_title_room_ends_just_before_the_hamburger() {
    let model = model(3, "AURA-HARNESS", 1300.0);
    let layout = Layout::of(&model);
    let title = layout.title.expect("room for the title");
    let gap = layout.side_toggle.x - end(title.rect);
    assert!((0.0..=8.0).contains(&gap), "{gap}");
}

#[test]
fn the_pointer_hits_what_is_drawn() {
    let layout = Layout::of(&model(2, "AURA-HARNESS", 1300.0));
    assert_eq!(layout.hit(middle(layout.tabs[0])), Some(Hit::Tab(0)));
    assert_eq!(layout.hit(middle(layout.tabs[1])), Some(Hit::Tab(1)));
    assert_eq!(layout.hit(middle(layout.plus)), Some(Hit::New));
    let between = Point::new(end(layout.tabs[0]) + 1.0, layout.plus.center_y());
    assert_eq!(layout.hit(between), None);
    assert_eq!(layout.hit(Point::new(10.0, 2.0)), None, "above the boxes");
    assert_eq!(layout.hit(layout.brand), None, "AURA is no button");
    let title = layout.title.clone().expect("room for a title").rect;
    assert_eq!(layout.hit(middle(title)), None, "the title is no button");
    let toggle = middle(layout.side_toggle);
    assert_eq!(layout.hit(toggle), Some(Hit::SideToggle));
    assert_eq!(layout.hit(middle(layout.controls[0])), Some(Hit::Minimize));
    assert_eq!(layout.hit(middle(layout.controls[1])), Some(Hit::Maximize));
    assert_eq!(layout.hit(middle(layout.controls[2])), Some(Hit::Power));
}

#[test]
fn a_dragged_tab_takes_the_place_of_the_box_under_it() {
    let layout = Layout::of(&model(3, "AURA-HARNESS", 1300.0));
    for (index, tab) in layout.tabs.iter().enumerate() {
        assert_eq!(layout.slot(tab.center_x()), Some(index));
    }
    assert_eq!(layout.slot(0.0), Some(0), "left of the row");
    assert_eq!(layout.slot(1200.0), Some(2), "right of the row");
    let gap = end(layout.tabs[0]) + 0.5;
    assert_eq!(layout.slot(gap), Some(0));
    assert_eq!(Layout::default().slot(10.0), None);
}

#[test]
fn the_window_boxes_stay_reachable_when_tabs_crowd_the_bar() {
    let layout = Layout::of(&model(20, "AURA-HARNESS", 300.0));
    assert_eq!(layout.title, None);
    assert_eq!(layout.hit(middle(layout.controls[1])), Some(Hit::Maximize));
    assert_eq!(layout.hit(middle(layout.controls[2])), Some(Hit::Power));
    let toggle = middle(layout.side_toggle);
    assert_eq!(layout.hit(toggle), Some(Hit::SideToggle));
}

#[test]
fn the_title_is_cut_to_its_room() {
    let model_ = model(2, "A RATHER LONG PROJECT NAME / AGENT", 480.0);
    let layout = Layout::of(&model_);
    let text = layout.title.expect("room for a short title").text;
    assert!(text.ends_with(".."), "{text:?}");
    assert!(text.starts_with("A RATHER"), "{text:?}");
}

#[test]
fn the_title_sits_in_the_middle_of_the_bar_when_it_fits() {
    let wide = model(3, "ZODE-WEBSITE / AGENT", 1300.0);
    let title = Layout::of(&wide).title.expect("room for a title");
    let middle = wide.x + wide.width / 2.0;
    assert!((title.center - middle).abs() <= 0.5, "{title:?}");

    let narrow = model(3, "A RATHER LONG PROJECT NAME / AGENT", 480.0);
    let title = Layout::of(&narrow).title.expect("room for a title");
    let half = title.text.width() as f32 * unit(&narrow.metrics) / 2.0;
    assert!(
        title.center - half >= title.rect.x,
        "kept inside its room: {title:?}"
    );
}

#[test]
fn wider_numbers_get_wider_boxes() {
    let layout = Layout::of(&model(100, "", 4000.0));
    assert!(layout.tabs[99].width > layout.tabs[0].width);
}

#[test]
fn labels_are_cut_by_columns() {
    assert_eq!(fit("AGENT", 5), "AGENT");
    assert_eq!(fit("AGENTS", 5), "AGE..");
    assert_eq!(fit("日本語の名前", 6), "日本..");
    assert_eq!(fit("AGENT", 2), "");
}

#[test]
fn the_bar_notices_what_the_pointer_is_over() {
    let mut bar = Bar::default();
    let model = model(2, "AURA-HARNESS", 1300.0);
    bar.update(model.clone(), None);
    assert_eq!(bar.hover(), None);
    assert_eq!(bar.title(), Some("AURA-HARNESS"));
    assert_eq!(bar.labels(), ["AURA", "1", "2", "AURA-HARNESS"]);
    let at = bar.spot(Hit::Tab(1)).expect("drawn");
    bar.update(model.clone(), Some(at));
    assert_eq!(bar.hover(), Some(Hit::Tab(1)));
    let at = bar.spot(Hit::SideToggle).expect("drawn");
    bar.update(model, Some(at));
    assert_eq!(bar.hover(), Some(Hit::SideToggle));
}

#[test]
fn the_plus_and_menu_boxes_hold_carbon_icons_in_their_middles() {
    use crate::scene::{Fill, Layers};
    use crate::text::TextSystem;
    let mut bar = Bar::default();
    bar.update(model(2, "AURA-HARNESS", 1300.0), None);
    let mut text = TextSystem::new();
    let mut out = Layers::default();
    bar.quads(&mut text, &mut out);
    let layout = &bar.layout;
    for rect in [layout.plus, layout.side_toggle] {
        let icon = out
            .under
            .iter()
            .find(|q| q.fill == Fill::Mask && rect.contains(Point::new(q.x as f32, q.y as f32)))
            .unwrap_or_else(|| panic!("an icon in {rect:?}"));
        let (w, h) = (icon.w as f32, icon.h as f32);
        assert!(w <= rect.width && h <= rect.height, "{icon:?} in {rect:?}");
        let centre = (icon.x as f32 + w / 2.0, icon.y as f32 + h / 2.0);
        assert!(
            (centre.0 - rect.center_x()).abs() <= 1.0,
            "{icon:?} in {rect:?}"
        );
        assert!(
            (centre.1 - rect.center_y()).abs() <= 1.0,
            "{icon:?} in {rect:?}"
        );
    }
}

#[test]
fn a_lit_icon_box_has_rounded_corners_and_a_lit_tab_square_ones() {
    use crate::scene::{Fill, Layers};
    use crate::text::TextSystem;
    let model = model(2, "AURA-HARNESS", 1300.0);
    let hover = crate::geom::rgba(model.palette.hover);
    let mut bar = Bar::default();
    let hits = [
        Hit::New,
        Hit::Overview,
        Hit::SideToggle,
        Hit::Power,
        Hit::Maximize,
        Hit::Tab(1),
    ];
    for hit in hits {
        let at = {
            bar.update(model.clone(), None);
            bar.spot(hit).expect("drawn")
        };
        bar.update(model.clone(), Some(at));
        assert_eq!(bar.hover(), Some(hit));
        let (mut text, mut out) = (TextSystem::new(), Layers::default());
        bar.quads(&mut text, &mut out);
        let rect = bar.layout.rect(hit).expect("drawn");
        let fill = out
            .under
            .iter()
            .find(|q| q.fill == Fill::Solid && q.color == hover)
            .unwrap_or_else(|| panic!("{hit:?}: a hover fill"));
        assert_eq!((fill.w as f32, fill.h as f32), (rect.width, rect.height));
        let radius = if matches!(hit, Hit::Tab(_)) { 0 } else { 3 };
        assert_eq!(fill.radius, radius, "{hit:?}");
    }
}

#[test]
fn the_drawn_bar_is_hit_where_the_layout_hits() {
    let model = model(3, "AURA-HARNESS", 1300.0);
    let layout = Layout::of(&model);
    let look = view::Look {
        model: &model,
        layout: &layout,
        hover: None,
    };
    let mut out = Layers::default();
    let frame = crate::text::with(|text| {
        let colors = (&model.palette, &model.metrics);
        crate::zui_paint::draw(&look.view(), area(&model), colors, text, &mut out)
    });
    let mut points: Vec<Point> = layout.tabs.iter().map(|tab| middle(*tab)).collect();
    points.extend([layout.overview, layout.plus, layout.side_toggle].map(middle));
    points.extend(layout.controls.map(middle));
    points.push(Point::new(
        end(layout.tabs[0]) + 1.0,
        layout.plus.center_y(),
    ));
    points.push(layout.brand);
    for at in points {
        let drawn = frame.hit(zui::Point::new(at.x, at.y)).cloned();
        assert_eq!(drawn, layout.hit(at).map(view::key), "at {at:?}");
    }
}
