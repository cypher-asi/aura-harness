use super::*;
#[test]
fn preview_and_phone_use_identical_controls_and_hit_regions() {
    let mut app = App::preview();
    let mut view = View::default();
    view.arrange(&app, 393, 852, 1., false);
    let phone: Vec<_> = view
        .controls
        .iter()
        .map(|c| (c.label.clone(), c.rect))
        .collect();
    view.arrange(&app, 393, 852, 1., true);
    let desktop: Vec<_> = view
        .controls
        .iter()
        .filter(|c| c.label != "Desktop view")
        .map(|c| (c.label.clone(), c.rect))
        .collect();
    assert_eq!(phone, desktop);
    assert!(phone
        .iter()
        .all(|(_, r)| r.x >= 0. && r.y >= 0. && r.x + r.w <= 393. && r.y + r.h <= 852.));
    assert!(phone.iter().any(|(label, _)| label == "Design studio"));
    for label in [
        "Engineering",
        "Chats",
        "Engineering",
        "Settings",
        "History",
        "Back",
    ] {
        let action = view
            .controls
            .iter()
            .find(|c| c.label == label)
            .unwrap()
            .action
            .clone();
        app.activate(action);
        view.arrange(&app, 393, 852, 1., false);
    }
    let r = view
        .controls
        .iter()
        .find(|c| c.label == "Allow")
        .unwrap()
        .rect;
    app.activate(view.hit(r.x + r.w / 2., r.y + r.h / 2.).unwrap());
    assert!(app.account.agents["coordinator"].approvals.is_empty());
}

/// Explicit GPU smoke test on a developer workstation or a graphics-enabled runner.
#[test]
#[ignore = "requires a graphics adapter"]
fn render_phone_frame() {
    let mut app = App::preview();
    let mut view = View::default();
    if let Ok(screen) = std::env::var("AURA_PREVIEW_SCREEN") {
        app.activate(Tap::Channel("engineering".into()));
        if screen == "settings" {
            app.activate(Tap::Screen(crate::Screen::Settings));
        }
    }
    view.arrange(&app, 393, 852, 1., false);
    let mut gpu = aura_ui_wgpu::gpu::Offscreen::new().unwrap();
    let pixels = gpu.read(&view.scene, view.text.atlas_mut());
    assert_eq!(pixels.len(), 393 * 852 * 4);
    assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[0] > 170));
    if let Some(path) = std::env::var_os("AURA_PREVIEW_IMAGE") {
        image::save_buffer(path, &pixels, 393, 852, image::ColorType::Rgba8).unwrap();
    }
}

#[test]
fn wide_desktop_opens_the_same_channel_composer_and_tools() {
    let mut app = App::preview();
    app.compact = false;
    let mut view = View::default();
    for label in [
        "Engineering",
        "Message tools",
        "Choose model",
        "Back",
        "Settings",
        "Usage",
        "Back",
    ] {
        view.arrange(&app, 1060, 740, 1., true);
        let button = view.controls.iter().find(|c| c.label == label).unwrap();
        assert!(button.rect.x >= 220.);
        app.activate(button.action.clone());
    }
    app.edit(Field::Composer, "working draft".into());
    app.activate(Tap::Preview);
    view.arrange(&app, 1060, 740, 1., true);
    assert!(view.controls.iter().any(|c| c.label == "Message tools"));
    assert_eq!(app.value(Field::Composer), "working draft");
}

#[test]
fn picked_channel_survives_sending_and_opens_by_id() {
    let mut app = App::preview();
    app.activate(Tap::Channel("engineering".into()));
    app.edit(Field::Composer, "Visit #des".into());
    let mut view = View::default();
    view.arrange(&app, 393, 852, 1., false);
    let pick = view
        .controls
        .iter()
        .find(|c| c.label == "#design")
        .unwrap()
        .action
        .clone();
    app.activate(pick);
    assert!(app.value(Field::Composer).contains("aura-channel:design"));
    app.activate(Tap::Send);
    view.arrange(&app, 393, 852, 1., false);
    let link = view
        .controls
        .iter()
        .find(|c| c.label == "#design")
        .unwrap()
        .action
        .clone();
    app.activate(link);
    assert_eq!(app.channel, "design");
}
