use super::preview_sync_tests::test_app;
use super::*;

fn render(
    app: &mut VelocimdApp,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            time: Some(1.0),
            events,
            ..Default::default()
        },
        |root| {
            app.ui_probe.begin();
            app.handle_shortcuts(ctx);
            egui::Frame::central_panel(root.style())
                .inner_margin(egui::Margin::same(APP_PADDING))
                .show(root, |ui| app.app_body(ui, ctx));
            app.finish_ui_probe(ctx);
        },
    )
}

fn setup() -> (tempfile::TempDir, VelocimdApp, egui::Context) {
    let (temp, mut app) = test_app("# Probe fixture\n\nExact content.");
    app.state.add_folder_tab(temp.path().to_path_buf());
    let ctx = egui::Context::default();
    app.state.theme.apply_to(&ctx);
    egui_extras::install_image_loaders(&ctx);
    for _ in 0..4 {
        render(&mut app, &ctx, vec![]);
    }
    (temp, app, ctx)
}

fn rect(value: &serde_json::Value) -> egui::Rect {
    let n = |index: usize| value[index].as_f64().unwrap() as f32;
    egui::Rect::from_min_size(egui::pos2(n(0), n(1)), egui::vec2(n(2), n(3)))
}

fn control_rect(app: &VelocimdApp, id: &str) -> egui::Rect {
    let snapshot: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    let control = snapshot["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|control| control["id"] == id)
        .unwrap_or_else(|| panic!("missing control {id}"));
    rect(&control["rect"])
}

fn click_at(app: &mut VelocimdApp, ctx: &egui::Context, pos: egui::Pos2) {
    for pressed in [true, false] {
        render(
            app,
            ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    render(app, ctx, vec![]);
}

#[test]
fn folder_tab_contains_its_own_close_target_and_version_sits_above_the_tabs() {
    let (temp, mut app, ctx) = setup();
    let other = temp.path().join("other");
    app.state.add_folder_tab(other.clone());
    app.state.active_folder_tab = 0;
    app.set_ui_probe(true);
    render(&mut app, &ctx, vec![]);
    let before: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    let tab = rect(&before["regions"]["tab_frame:1"]);
    let close = before["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "tab-close:1")
        .unwrap();
    let close = rect(&close["rect"]);
    assert!(tab.contains_rect(close));
    let version = rect(&before["regions"]["version"]);
    assert!(version.is_positive() && version.bottom() <= tab.top());
    let top = rect(&before["regions"]["top_bar"]);
    assert!(
        version.right() > top.right() - 12.0 && version.right() <= top.right(),
        "version must stay right-aligned above the folder panel"
    );
    assert!(
        (0.0..=2.0).contains(&(top.top() - version.bottom())),
        "version must sit just outside the folder panel"
    );
    let document_id = app.state.active_document().unwrap().id;
    click_at(&mut app, &ctx, close.center());
    assert_eq!(app.state.folder_tabs.len(), 1);
    assert_eq!(
        app.state.folder_tabs[0].path,
        temp.path().canonicalize().unwrap()
    );
    assert_eq!(app.state.active_document().unwrap().id, document_id);
}

#[test]
fn folder_highlight_tracks_the_file_not_the_last_browsed_folder() {
    let (temp, mut app, ctx) = setup();
    let nested = temp.path().join("nested");
    std::fs::create_dir(&nested).unwrap();
    let file = nested.join("note.md");
    std::fs::write(&file, "# Actual location").unwrap();
    assert!(app.state.open_file(file));
    assert!(app.state.add_folder_tab(temp.path().join("other")));
    app.set_ui_probe(true);
    render(&mut app, &ctx, vec![]);
    let snapshot: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    let selected: Vec<_> = snapshot["controls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["id"].as_str().unwrap().starts_with("tab:") && c["selected"] == true)
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(selected, ["tab:1"]);
}

#[test]
fn closing_the_active_folder_through_its_x_saves_and_restores_the_previous_note() {
    let (temp, mut app, ctx) = setup();
    let previous = temp.path().join("Previous.md");
    fs::write(&previous, "previous text").unwrap();
    assert!(app.state.open_file(previous.clone()));
    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    let current = other.join("Current.md");
    fs::write(&current, "before edit").unwrap();
    assert!(app.state.open_file(current.clone()));
    app.state
        .active_document_mut()
        .unwrap()
        .set_content("after edit\r\n".into());
    app.set_ui_probe(true);
    render(&mut app, &ctx, vec![]);
    let close = control_rect(&app, "tab-close:1");
    click_at(&mut app, &ctx, close.center());
    assert_eq!(fs::read(&current).unwrap(), b"after edit\r\n");
    assert_eq!(
        app.state.active_document().unwrap().path,
        Some(previous.canonicalize().unwrap())
    );
    assert_eq!(app.state.folder_tabs.len(), 1);
    assert!(
        !app.state
            .documents
            .iter()
            .any(|doc| doc.path.as_deref() == Some(current.canonicalize().unwrap().as_path()))
    );
    assert!(
        control_rect(&app, "tab-close:0").is_positive(),
        "remaining tab still has its X"
    );
}

#[test]
fn closing_the_last_folder_keeps_the_split_and_centers_a_button_in_each_blank_pane() {
    let (temp, mut app, ctx) = setup();
    app.state.documents.clear();
    let path = temp.path().join("Last.md");
    fs::write(&path, "last note").unwrap();
    assert!(app.state.open_file(path));
    app.state.split_ratio = 0.61;
    app.set_ui_probe(true);
    render(&mut app, &ctx, vec![]);
    let before: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    let close = control_rect(&app, "tab-close:0");
    click_at(&mut app, &ctx, close.center());
    assert!(app.state.folder_tabs.is_empty());
    assert!(app.state.working_folder.is_none());
    assert!(app.state.active_document().is_none());
    let output = render(&mut app, &ctx, vec![]);
    let snapshot: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    let regions = &snapshot["regions"];
    for region in ["editor_pane", "preview_pane", "divider"] {
        assert_eq!(regions[region], before["regions"][region], "moved {region}");
    }
    let tokens = app.tokens();
    for name in ["editor", "preview"] {
        let panel = rect(&regions[name]);
        let old_panel = rect(&before["regions"][name]);
        assert!((panel.left() - old_panel.left()).abs() < 1.0);
        assert!((panel.right() - old_panel.right()).abs() < 1.0);
        assert!(
            output.shapes.iter().any(|item| matches!(
                &item.shape,
                egui::Shape::Rect(shape) if shape.rect == panel
                    && shape.corner_radius == egui::CornerRadius::same(6)
                    && shape.fill == tokens.panel_bg
                    && shape.stroke == egui::Stroke::new(1.0, tokens.border)
            )),
            "missing the normal {name} frame"
        );
        let content = if name == "editor" {
            let gutter = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Rect(shape)
                        if shape.fill == tokens.chrome_bg
                            && shape.rect.min == panel.min
                            && (shape.rect.bottom() - panel.bottom()).abs() < 1.0
                            && shape.rect.width() < panel.width() * 0.5 =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .expect("editor gutter is still visible");
            panel.with_min_x(gutter.right())
        } else {
            panel
        };
        let button = control_rect(&app, &format!("open-working-folder:{name}"));
        assert!(content.contains_rect(button));
        assert!(button.center().distance(content.center()) < 1.0);
    }

    let session = temp.path().join("state.json");
    app.state.save_to(&session).unwrap();
    let restored = VelocimdApp::from_state(AppState::load_from(&session).unwrap());
    assert!(restored.state.active_folder_path().is_none());
    assert!(restored.state.active_document().is_none());
    assert!(
        restored.working_folder_prompted,
        "don't reopen the picker on restart"
    );
}

#[test]
fn an_open_folder_without_a_note_keeps_blank_panes_without_picker_buttons() {
    let (_temp, mut app, ctx) = setup();
    app.state.documents.clear();
    app.set_ui_probe(true);
    render(&mut app, &ctx, vec![]);
    let snapshot: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    assert!(rect(&snapshot["regions"]["editor"]).is_positive());
    assert!(rect(&snapshot["regions"]["preview"]).is_positive());
    assert!(
        !snapshot["controls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("open-working-folder")))
    );
    assert!(app.state.active_document().is_none());
}

#[test]
fn probe_is_opt_in_read_only_and_observes_changed_frames_only() {
    let (_temp, mut app, ctx) = setup();
    assert_eq!(app.ui_snapshot(), "{}");
    let state_before = serde_json::to_value(&app.state).unwrap();
    let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let sink = calls.clone();
    app.set_ui_probe_observer(Box::new(move |s| sink.borrow_mut().push(s.into())));
    let disabled = render(&mut app, &ctx, vec![]);
    assert!(calls.borrow().is_empty());
    app.set_ui_probe(true);
    let enabled = render(&mut app, &ctx, vec![]);
    assert_eq!(
        format!("{:?}", disabled.shapes),
        format!("{:?}", enabled.shapes),
        "probe must not change any rendered shape"
    );
    assert_eq!(serde_json::to_value(&app.state).unwrap(), state_before);
    assert_eq!(calls.borrow().len(), 1);
    render(&mut app, &ctx, vec![]);
    assert_eq!(
        calls.borrow().len(),
        1,
        "unchanged snapshots must not be emitted"
    );
    app.set_ui_probe(false);
    render(&mut app, &ctx, vec![]);
    assert_eq!(calls.borrow().len(), 1);
    assert_eq!(app.ui_snapshot(), "{}");
}

#[test]
fn tabs_and_command_strip_use_rounded_panels_with_matching_control_insets() {
    let (_temp, mut app, ctx) = setup();
    app.set_ui_probe(true);
    let output = render(&mut app, &ctx, vec![]);
    let snapshot: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    let regions = &snapshot["regions"];
    let header = rect(&regions["top_bar"]);
    let commands = rect(&regions["command_bar"]);
    let tab = rect(&regions["tab_frame:0"]);
    let mode = snapshot["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "toolbar:split" && c["selected"] == true)
        .unwrap();
    let mode = rect(&mode["rect"]);
    let frame_at = |bounds| {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape) if shape.rect == bounds && !shape.stroke.is_empty() => {
                    Some(shape)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no visible outline at {bounds:?}"))
    };
    let tokens = app.tokens();
    for panel in [header, commands] {
        let shape = frame_at(panel);
        assert_eq!(shape.corner_radius, egui::CornerRadius::same(6));
        assert_eq!(shape.stroke, egui::Stroke::new(1.0, tokens.border));
        assert_eq!(shape.stroke_kind, egui::StrokeKind::Inside);
        assert_eq!(shape.fill, tokens.panel_bg);
    }
    assert!(header.bottom() < commands.top(), "panel borders overlap");
    for (panel, control) in [(header, tab), (commands, mode)] {
        // Compare each actual painted control outline, not only the larger hit box.
        let painted = frame_at(control).rect;
        assert!((painted.top() - panel.top() - 5.0).abs() < 0.25);
        assert!((panel.bottom() - painted.bottom() - 5.0).abs() < 0.25);
    }
}

#[test]
fn real_response_geometry_order_and_pointer_mode_routing() {
    let (_temp, mut app, ctx) = setup();
    app.set_ui_probe(true);
    render(&mut app, &ctx, vec![]);
    let snapshot: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    assert_eq!(snapshot["schema"], 1);
    assert_eq!(snapshot["viewport"], serde_json::json!([1000.0, 700.0]));
    assert_eq!(
        snapshot["active_content"],
        "# Probe fixture\n\nExact content."
    );
    let controls = snapshot["controls"].as_array().unwrap();
    let toolbar: Vec<_> = controls
        .iter()
        .filter(|c| c["id"].as_str().unwrap().starts_with("toolbar:"))
        .collect();
    assert_eq!(
        toolbar
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![
            "toolbar:new",
            "toolbar:open-folder",
            "toolbar:open-file",
            "toolbar:save",
            "toolbar:save-as",
            "toolbar:close",
            "toolbar:edit",
            "toolbar:split",
            "toolbar:preview",
            "toolbar:cycle",
            "toolbar:theme"
        ]
    );
    for (index, c) in toolbar.iter().enumerate() {
        let r = c["rect"].as_array().unwrap();
        assert_eq!(r[2], 30.0);
        assert_eq!(r[3], 28.0);
        assert_eq!(c["enabled"], true);
        if index > 0 {
            assert!(r[0].as_f64().unwrap() > toolbar[index - 1]["rect"][0].as_f64().unwrap());
        }
    }
    for id in ["filename", "tab:0"] {
        assert!(controls.iter().any(|c| c["id"] == id));
    }
    for id in ["editor", "preview", "divider"] {
        assert!(snapshot["regions"][id][2].as_f64().unwrap() > 0.0);
    }
    let edit = toolbar.iter().find(|c| c["id"] == "toolbar:edit").unwrap();
    let r = &edit["rect"];
    let pos = egui::pos2(
        (r[0].as_f64().unwrap() + r[2].as_f64().unwrap() / 2.0) as f32,
        (r[1].as_f64().unwrap() + r[3].as_f64().unwrap() / 2.0) as f32,
    );
    for pressed in [true, false] {
        render(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    render(&mut app, &ctx, vec![]);
    assert_eq!(app.state.mode, EditorMode::Edit);
    let after: serde_json::Value = serde_json::from_str(&app.ui_snapshot()).unwrap();
    assert_eq!(after["mode"], "Edit");
    assert!(after["regions"].get("preview").is_none());
    assert!(after["regions"].get("divider").is_none());
    assert!(
        after["controls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == "toolbar:edit" && c["selected"] == true)
    );
}

#[test]
fn chrome_has_one_target_independent_painter_and_no_html_toolbar() {
    let browser = include_str!("browser.rs");
    assert!(
        !browser.contains("fn command_bar("),
        "browser must use the shared icon bar"
    );
    assert!(
        !browser.contains("fn folder_tabs("),
        "browser must use the shared tab painter"
    );
    let host = include_str!("../../index.html");
    assert!(
        !host.contains("<nav"),
        "ordinary host must not duplicate editor controls"
    );
}
