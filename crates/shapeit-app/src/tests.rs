#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;

fn app_in(dir: &std::path::Path) -> ShapeItApp {
    // The toolbar repeats menu names; tests that click menu items by
    // name run without it, and its own test turns it on.
    let settings = Settings {
        language: "en".into(),
        toolbar: false,
        ..Settings::default()
    };
    let mut app = ShapeItApp::new(
        Localizer::new(Language::English),
        Startup {
            paths: Some(Paths::portable_in(dir)),
            settings,
            load_notice: None,
            software_render: false,
            measure: None,
            assets: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")),
            open: None,
        },
    );
    app.start.pictures = false;
    // Tests never touch the keyring of the machine.
    app.secrets = std::sync::Arc::new(shapeit_secrets::MemoryStore::default());
    app
}

fn harness(app: ShapeItApp) -> Harness<'static, ShapeItApp> {
    // A window of an ordinary size: the panels and the view both fit.
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app);
    // The window falls back to system fonts for symbols such as ⌘; the test
    // harness has no system fonts, so symbols it cannot draw become boxes
    // here instead of failing the test.
    h.ctx
        .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
    // The first rebuild may still be running on a slow machine; its
    // spinner would keep `run` from settling.
    settle(&mut h);
    h
}

#[test]
fn start_screen_shows_its_empty_state() {
    let dir = tempfile::tempdir().unwrap();
    let h = harness(app_in(dir.path()));
    h.get_by_label("Start");
    h.get_by_label("No documents yet. Recent files will appear here.");
}

#[test]
fn shortcut_opens_settings_and_choices_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));

    h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    h.run();
    assert!(h.state().settings_open);

    h.get_by_label("Green").click();
    h.run();
    assert_eq!(h.state().settings.accent, "green");

    h.get_by_label("Русский").click();
    h.run();
    h.get_all_by_label("Настройки").next().unwrap();

    let file = Paths::portable_in(dir.path()).settings_file();
    let (saved, _) = shapeit_settings::load(&file);
    assert_eq!(saved.accent, "green");
    assert_eq!(saved.language, "ru");
}

#[test]
fn the_file_menu_lists_commands_with_shortcuts() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("File").click();
    h.run();
    h.get_by_label_contains("Settings…").click();
    h.run();
    assert!(h.state().settings_open);
}

#[test]
fn a_set_aside_settings_file_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.notices.clear();
    let app = ShapeItApp::new(
        Localizer::new(Language::English),
        Startup {
            paths: app.paths.clone(),
            settings: app.settings.clone(),
            load_notice: Some(LoadNotice::SetAside("settings.toml.bak".into())),
            software_render: false,
            measure: None,
            assets: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")),
            open: None,
        },
    );
    let mut h = harness(app);
    assert_eq!(h.state().notices.len(), 1);
    h.get_by_label("OK").click();
    h.run();
    assert!(h.state().notices.is_empty());
}

#[test]
fn help_menu_opens_about_and_the_update_setting_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));

    h.get_by_label("Help").click();
    h.run();
    h.get_by_label("About ShapeIt").click();
    h.run();
    assert!(h.state().about_open);
    h.get_by_label_contains("Version ");

    h.state_mut().settings_open = true;
    h.run();
    h.get_by_label("Check for updates on start").scroll_to_me();
    h.run();
    h.get_by_label("Check for updates on start").click();
    h.run();
    assert!(!h.state().settings.updates.check);
    let file = Paths::portable_in(dir.path()).settings_file();
    let (saved, _) = shapeit_settings::load(&file);
    assert!(!saved.updates.check);
}

#[test]
fn a_new_theme_is_made_in_the_editor_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().settings_open = true;
    h.run();
    h.get_by_label("Edit theme…").click();
    h.run();
    h.get_by_label("Theme editor");
    h.get_by_label("Save").click();
    h.run();
    assert!(h.state().theme_editor.is_none());
    assert_eq!(h.state().settings.theme, "user-my-theme");
    let paths = Paths::portable_in(dir.path());
    assert!(paths.themes_dir().join("user-my-theme.toml").is_file());

    // The saved theme is offered again on the next start.
    let again = app_in(dir.path());
    assert!(again.user_themes.iter().any(|t| t.id == "user-my-theme"));
}

#[test]
fn the_system_accent_is_offered() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().settings_open = true;
    h.run();
    h.get_by_label("System").click();
    h.run();
    assert_eq!(h.state().settings.accent, "system");
}

#[test]
fn f1_opens_help_about_what_is_on_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.key_press(Key::F1);
    h.run();
    assert_eq!(h.state().help.as_ref().map(|w| w.article), Some("start"));
    assert_eq!(h.query_all_by_label("Getting started").count(), 2);

    h.state_mut().settings_open = true;
    h.run();
    h.key_press(Key::F1);
    h.run();
    assert_eq!(h.state().help.as_ref().map(|w| w.article), Some("settings"));
}

#[test]
fn report_a_problem_shows_a_redacted_report() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Help").click();
    h.run();
    h.get_by_label("Report a problem…").click();
    h.run();
    assert!(h.state().report.is_some());
    h.get_by_label("Copy");
}

#[test]
fn view_commands_turn_the_camera() {
    use shapeit_render::camera::{Projection, StandardView};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().start_closed = true;
    h.run();
    h.get_by_label("3D view");
    h.get_by_label("View").click();
    h.run();
    h.get_by_label_contains("Top").click();
    h.run();
    let mut top = shapeit_render::camera::Camera::default();
    top.set_view(StandardView::Top);
    assert_eq!(h.state().viewport.camera.pitch, top.pitch);

    h.key_press(Key::Num1);
    h.run();
    let mut front = shapeit_render::camera::Camera::default();
    front.set_view(StandardView::Front);
    assert_eq!(h.state().viewport.camera.yaw, front.yaw);

    h.key_press(Key::Num5);
    h.run();
    assert_eq!(
        h.state().viewport.camera.projection,
        Projection::Orthographic
    );
}

#[test]
fn the_start_card_can_be_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Close").click();
    h.run();
    assert!(h.query_by_label("Start").is_none());
    h.key_press(Key::F1);
    h.run();
    assert_eq!(h.state().help.as_ref().map(|w| w.article), Some("viewport"));
}

/// Waits for the model and draws the result.
fn settle(h: &mut Harness<'static, ShapeItApp>) {
    // A click is handled in the next frame; then the rebuild starts.
    h.step();
    let ctx = h.ctx.clone();
    h.state_mut().workspace.wait(&ctx);
    h.run();
}

#[test]
fn bodies_are_made_combined_undone_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();

    // Model ▸ Box, then a cylinder through it.
    h.get_by_label("Model").click();
    h.run();
    h.get_by_label_contains("Shapes").click();
    h.run();
    h.get_by_label("Box").click();
    h.run();
    // It waits for a click on the grid; Enter puts it beside the rest.
    assert_eq!(h.state().workspace.document().steps.len(), 0);
    assert!(h.state().viewport.placing.is_some());
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    h.get_by_label("Body 1");
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    h.state_mut().run_command(&ctx, CommandId::AddCylinder);
    h.state_mut().place(None);
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
    // Through the box: the cylinder's parameters are a step to edit.
    let cylinder = h.state().workspace.document().steps[1].id;
    h.state_mut().workspace.change("Move", |d| {
        if let Some(step) = d.steps.iter_mut().find(|s| s.id == cylinder) {
            step.operation = shapeit_document::Operation::Primitive {
                primitive: shapeit_core::Primitive::Cylinder {
                    radius: 5.0,
                    height: 40.0,
                },
                at: [10.0, 10.0, -10.0],
            };
        }
    });
    settle(&mut h);

    // Box first, then the cylinder: subtract.
    let ids: Vec<_> = h.state().workspace.built.meshes.keys().copied().collect();
    h.state_mut().workspace.select(Some(ids[0]), false);
    h.state_mut().workspace.select(Some(ids[1]), true);
    h.state_mut().run_command(&ctx, CommandId::Subtract);
    settle(&mut h);
    let built = &h.state().workspace.built;
    assert!(built.errors.is_empty(), "{:?}", built.errors);
    assert_eq!(built.meshes.len(), 1);

    // Undo brings the cylinder back; redo takes it again.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
    h.state_mut().run_command(&ctx, CommandId::Redo);
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);

    // Saving writes a file that opens again with the same history.
    let path = dir.path().join("Деталь.shapeit");
    h.state_mut().workspace.save_to(&path).unwrap();
    assert!(!h.state().workspace.editor.is_dirty());
    let saved = h.state().workspace.document().clone();
    h.state_mut().workspace.clear();
    h.state_mut().open_file(&path);
    settle(&mut h);
    assert_eq!(h.state().workspace.document(), &saved);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
}

#[test]
fn a_boolean_needs_two_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::AddSphere);
    h.state_mut().place(None);
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::Union);
    h.run();
    h.get_by_label_contains("Select two bodies or more");
}

#[test]
fn closing_with_unsaved_changes_asks_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.state_mut().place(None);
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::New);
    h.run();
    h.get_by_label("Save changes?");
    h.get_by_label("Don't save").click();
    settle(&mut h);
    assert!(h.state().workspace.built.meshes.is_empty());
    assert!(!h.state().workspace.editor.is_dirty());
}

#[test]
fn an_example_opens_as_a_new_document() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_all_by_label("Examples").next().unwrap();
    h.get_by_label("Game die").click();
    settle(&mut h);
    let state = h.state();
    assert!(
        state.workspace.path.is_none(),
        "the example itself is never written"
    );
    assert_eq!(state.workspace.name().as_deref(), Some("Game die"));
    assert_eq!(state.workspace.built.meshes.len(), 1);
    assert!(state.workspace.built.errors.is_empty());
    assert!(state.start_closed);
}

#[test]
fn opened_and_saved_files_become_recent() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.state_mut().place(None);
    settle(&mut h);
    let path = dir.path().join("Плита.shapeit");
    h.state_mut().workspace.save_to(&path).unwrap();
    h.state_mut().workspace.clear();
    h.state_mut().open_file(&path);
    settle(&mut h);
    assert_eq!(h.state().settings.recent, vec![path.display().to_string()]);
    // The start card lists it.
    h.state_mut().workspace.clear();
    h.state_mut().start_closed = false;
    settle(&mut h);
    h.get_by_label("Плита");
}

#[test]
fn a_file_of_a_newer_shapeit_opens_to_view_only() {
    let dir = tempfile::tempdir().unwrap();
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/shapeit/newer-readable.shapeit");
    let path = dir.path().join("Из новой версии.shapeit");
    std::fs::copy(&corpus, &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().open_file(&path);
    settle(&mut h);
    assert!(h.state().workspace.read_only);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    h.run();
    h.get_by_label_contains("ShapeIt 3.1.0");
    h.get_by_label("Check for updates");
    // Changes are refused, and it is never written over.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.state_mut().place(None);
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    assert!(h.state_mut().workspace.save_to(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

/// A 40 × 30 × 10 box, seen from the isometric view in an 800 × 600
/// viewport.
fn picking_scene() -> (
    Harness<'static, ShapeItApp>,
    tempfile::TempDir,
    shapeit_render::camera::Camera,
) {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().workspace.change("Box", |d| {
        d.push(shapeit_document::Operation::Primitive {
            primitive: shapeit_core::Primitive::Box {
                size: [40.0, 30.0, 10.0],
            },
            at: [0.0, 0.0, 0.0],
        })
    });
    settle(&mut h);
    let mut camera = shapeit_render::camera::Camera::default();
    camera.set_view(shapeit_render::camera::StandardView::Isometric);
    let (lo, hi) = h.state().workspace.bounds().unwrap();
    camera.frame((lo + hi) / 2.0, (hi - lo).length() / 2.0);
    (h, dir, camera)
}

#[test]
fn a_click_picks_the_vertex_edge_or_face_under_it() {
    use crate::picking::{self, Filter, View};
    use shapeit_document::commands::Part;
    use shapeit_render::glam::DVec3;

    let (h, _dir, camera) = picking_scene();
    let workspace = &h.state().workspace;
    let view = View {
        camera: &camera,
        width: 800.0,
        height: 600.0,
    };
    let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
    let corners: Vec<DVec3> = mesh
        .corners()
        .iter()
        .map(|p| DVec3::from(p.map(f64::from)))
        .collect();
    assert_eq!(corners.len(), 8);
    assert_eq!(mesh.edges.len(), 12);
    let eye = camera.eye();

    // The corner nearest the eye is picked as a vertex; the farthest is
    // behind the box and is not.
    let by_distance = |k: &usize| corners[*k].distance(eye);
    let near = (0..8)
        .min_by(|a, b| by_distance(a).total_cmp(&by_distance(b)))
        .unwrap();
    let far = (0..8)
        .max_by(|a, b| by_distance(a).total_cmp(&by_distance(b)))
        .unwrap();
    let at = view.project(corners[near]).unwrap();
    assert_eq!(
        picking::at(workspace, view, at, Filter::Auto),
        Some((body, Part::Vertex(near)))
    );
    let at = view.project(corners[far]).unwrap();
    assert_ne!(
        picking::at(workspace, view, at, Filter::Vertices),
        Some((body, Part::Vertex(far)))
    );

    // The middle of an edge at the nearest corner picks that edge.
    let edge = mesh
        .edges
        .iter()
        .position(|line| {
            let first = DVec3::from(line[0].map(f64::from));
            let last = DVec3::from(line[line.len() - 1].map(f64::from));
            first.distance(corners[near]) < 1e-6 || last.distance(corners[near]) < 1e-6
        })
        .unwrap();
    let line = &mesh.edges[edge];
    let middle = (DVec3::from(line[0].map(f64::from))
        + DVec3::from(line[line.len() - 1].map(f64::from)))
        / 2.0;
    let at = view.project(middle).unwrap();
    assert_eq!(
        picking::at(workspace, view, at, Filter::Auto),
        Some((body, Part::Edge(edge)))
    );
    // Edges only: still that edge. Vertices only: nothing so far from one.
    assert_eq!(
        picking::at(workspace, view, at, Filter::Edges),
        Some((body, Part::Edge(edge)))
    );
    assert_eq!(picking::at(workspace, view, at, Filter::Vertices), None);

    // The middle of the box's top is a face, or the body with Bodies.
    let top = view.project(DVec3::new(20.0, 15.0, 10.0)).unwrap();
    let face = picking::at(workspace, view, top, Filter::Auto);
    assert!(
        matches!(face, Some((b, Part::Face(_))) if b == body),
        "{face:?}"
    );
    assert_eq!(
        picking::at(workspace, view, top, Filter::Bodies),
        Some((body, Part::Body))
    );
    assert_eq!(picking::at(workspace, view, top, Filter::Edges), None);
    // Empty space picks nothing.
    let corner = shapeit_render::glam::DVec2::new(-390.0, -290.0);
    assert_eq!(picking::at(workspace, view, corner, Filter::Auto), None);
}

#[test]
fn a_box_picks_what_is_inside_or_what_it_touches() {
    use crate::picking::{self, Filter, View};
    use shapeit_document::commands::Part;
    use shapeit_render::glam::{DVec2, DVec3};

    let (mut h, _dir, camera) = picking_scene();
    let view = View {
        camera: &camera,
        width: 800.0,
        height: 600.0,
    };
    let workspace = &h.state().workspace;
    let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
    let all = (DVec2::new(-390.0, -290.0), DVec2::new(390.0, 290.0));

    assert_eq!(
        picking::in_box(workspace, view, all.0, all.1, Filter::Auto),
        vec![(body, Part::Body)]
    );
    assert_eq!(
        picking::in_box(workspace, view, all.0, all.1, Filter::Vertices).len(),
        8
    );
    assert_eq!(
        picking::in_box(workspace, view, all.0, all.1, Filter::Faces).len(),
        6
    );

    // A small box around one corner: drawn left to right it holds no whole
    // edge; drawn right to left it touches the corner's three edges.
    let corner = view
        .project(DVec3::from(mesh.corners()[0].map(f64::from)))
        .unwrap();
    let (a, b) = (corner - DVec2::splat(3.0), corner + DVec2::splat(3.0));
    assert!(picking::in_box(workspace, view, a, b, Filter::Edges).is_empty());
    assert_eq!(
        picking::in_box(workspace, view, b, a, Filter::Edges).len(),
        3
    );
    // Nor does it hold the whole body, though it touches it.
    assert!(picking::in_box(workspace, view, a, b, Filter::Bodies).is_empty());
    assert_eq!(
        picking::in_box(workspace, view, b, a, Filter::Bodies).len(),
        1
    );

    // Picked parts select their body; Shift takes one back out.
    let hits = picking::in_box(workspace, view, b, a, Filter::Edges);
    let workspace = &mut h.state_mut().workspace;
    workspace.pick_many(&hits, false);
    assert_eq!(workspace.parts.len(), 3);
    assert_eq!(workspace.selection, vec![body]);
    workspace.pick_part(Some(hits[0]), true);
    assert_eq!(workspace.parts.len(), 2);
    workspace.pick_part(Some(hits[1]), true);
    workspace.pick_part(Some(hits[2]), true);
    assert!(workspace.parts.is_empty());
    assert!(workspace.selection.is_empty());
    workspace.pick_part(Some(hits[0]), false);
    workspace.pick_part(None, false);
    assert!(workspace.parts.is_empty() && workspace.selection.is_empty());
}

#[test]
fn the_status_line_names_a_picked_edge() {
    use shapeit_document::commands::Part;

    let (mut h, _dir, _camera) = picking_scene();
    let workspace = &h.state().workspace;
    let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
    let long = (0..mesh.edges.len())
        .find(|&k| (crate::picking::edge_length(mesh, k).unwrap() - 40.0).abs() < 1e-3)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Edge(long))), false);
    h.run();
    h.get_by_label(&format!("Body 1, edge e{long}: 40.00 mm"));
}

#[test]
fn the_pick_filter_and_hiding_work_from_the_viewport() {
    let (mut h, _dir, _camera) = picking_scene();
    h.set_size(egui::vec2(1200.0, 800.0));
    h.run();
    h.get_by_label("Edges").click();
    h.run();
    assert_eq!(h.state().workspace.filter, crate::picking::Filter::Edges);

    let ctx = h.ctx.clone();
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(Some(body), false);
    h.state_mut()
        .viewport_action(&ctx, ViewportAction::HideSelected);
    assert!(h.state().workspace.selection.is_empty());
    assert!(h.state().workspace.document().looks[&body].hidden);
    // Hiding is not a step of the history.
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    h.state_mut().viewport_action(&ctx, ViewportAction::ShowAll);
    assert!(!h.state().workspace.document().looks[&body].hidden);
}

#[test]
fn a_proposal_is_shown_compared_and_accepted_as_one_step() {
    use serde_json::json;
    use shapeit_document::proposal::Author;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().workspace.change("Box", |d| {
        d.push(shapeit_document::Operation::Primitive {
            primitive: shapeit_core::Primitive::Box {
                size: [20.0, 20.0, 10.0],
            },
            at: [0.0, 0.0, 0.0],
        })
    });
    settle(&mut h);
    let before = h.state().workspace.document().clone();

    // The chat proposes a hole.
    let workspace = &mut h.state_mut().workspace;
    let proposal = workspace.propose(Author::Chat);
    let pin = proposal
        .run(
            "model.cylinder",
            &json!({"radius": 3, "height": 30, "at": [10, 10, -10]}),
        )
        .unwrap();
    proposal
        .run(
            "model.subtract",
            &json!({"target": "b1", "tools": [format!("b{}", pin.0)]}),
        )
        .unwrap();
    workspace.rebuild_proposal();
    settle(&mut h);

    // The document waits; the view compares.
    assert_eq!(h.state().workspace.document(), &before);
    h.get_by_label("Proposal from the chat");
    h.get_by_label("Changes: cylinder, subtract");
    let diff = &h.state().workspace.diff;
    let body = shapeit_document::StepId(1);
    assert_eq!(diff[&body].removed.len(), 2, "{diff:?}");
    assert_eq!(diff[&body].changed.len(), 2, "{diff:?}");
    assert!(!diff[&body].added.is_empty(), "{diff:?}");
    h.get_by_label("Added");
    h.get_by_label("Changed");
    h.get_by_label("Removed");
    let numbers = h.state().workspace.proposal_numbers().unwrap();
    let hole = std::f64::consts::PI * 9.0 * 10.0;
    assert!((numbers.volume_before - numbers.volume_after - hole).abs() < hole * 0.02);

    // Accepted: one step of undo, and the bar is gone.
    h.get_by_label("Accept").click();
    settle(&mut h);
    assert!(h.state().workspace.proposal.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 3);
    assert!(h.query_by_label("Proposal from the chat").is_none());
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(h.state().workspace.document(), &before);
}

#[test]
fn a_stale_proposal_is_played_again_and_a_rejected_one_leaves_nothing() {
    use serde_json::json;
    use shapeit_document::proposal::Author;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let workspace = &mut h.state_mut().workspace;
    workspace
        .propose(Author::External("Claude Desktop".into()))
        .run("model.sphere", &json!({"radius": 4}))
        .unwrap();
    workspace.rebuild_proposal();
    settle(&mut h);
    h.get_by_label("Proposal from Claude Desktop");

    // The person adds a box meanwhile: the proposal is stale.
    h.state_mut().workspace.change("Box", |d| {
        d.push(shapeit_document::Operation::Primitive {
            primitive: shapeit_core::Primitive::Box {
                size: [5.0, 5.0, 5.0],
            },
            at: [20.0, 0.0, 0.0],
        })
    });
    settle(&mut h);
    h.get_by_label("The document changed after this proposal was made.");
    assert!(h.query_by_label("Accept").is_none());
    h.get_by_label("Play again").click();
    settle(&mut h);
    h.get_by_label("Accept");
    assert_eq!(
        h.state()
            .workspace
            .proposal_built
            .as_ref()
            .unwrap()
            .meshes
            .len(),
        2
    );

    h.get_by_label("Reject").click();
    settle(&mut h);
    assert!(h.state().workspace.proposal.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
}

#[test]
fn an_mcp_client_of_the_window_proposes_and_the_person_decides() {
    use std::io::{BufRead, Write};

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().start_bridge(&ctx);
    h.state_mut().workspace.change("Box", |d| {
        d.push(shapeit_document::Operation::Primitive {
            primitive: shapeit_core::Primitive::Box {
                size: [20.0, 20.0, 10.0],
            },
            at: [0.0, 0.0, 0.0],
        })
    });
    settle(&mut h);

    // `shapeit mcp` finds the window by its session file.
    let data = Paths::portable_in(dir.path()).data;
    let sessions = shapeit_mcp::live::sessions_dir(&data);
    let (file, stream) = shapeit_mcp::live::find_window(&sessions).unwrap();
    assert_eq!(file.pid, std::process::id());
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(60)))
        .unwrap();
    let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
    let mut writer = stream;
    let mut ask = |message: serde_json::Value| -> serde_json::Value {
        writeln!(writer, "{message}").unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    ask(
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},
        "clientInfo":{"name":"tester","version":"1"}}}),
    );
    let call = |name: &str, arguments: serde_json::Value| {
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}})
    };
    let run = ask(call(
        "run",
        serde_json::json!({"command":"model.sphere","arguments":{"radius":4,"at":[10,10,10]}}),
    ));
    assert_eq!(run["result"]["isError"], false, "{run}");

    // The window shows the proposal; the document waits.
    settle(&mut h);
    settle(&mut h);
    h.get_by_label("Proposal from tester");
    assert_eq!(h.state().workspace.document().steps.len(), 1);

    // The client may not accept until the person allows it.
    let refused = ask(call("accept", serde_json::json!({})));
    assert_eq!(refused["result"]["isError"], true);
    h.state_mut().settings.accept_external = true;
    settle(&mut h);
    let accepted = ask(call("accept", serde_json::json!({})));
    assert_eq!(accepted["result"]["isError"], false, "{accepted}");
    settle(&mut h);
    assert!(h.state().workspace.proposal.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 2);

    // The session file goes with the window.
    drop(h);
    assert!(shapeit_mcp::live::sessions(&sessions).is_empty());
}

/// A chat model that answers from a script.
struct ScriptedModel {
    replies: std::sync::Mutex<Vec<serde_json::Value>>,
    sent: std::sync::Mutex<Vec<serde_json::Value>>,
}

impl shapeit_chat::Transport for ScriptedModel {
    fn complete(
        &self,
        _endpoint: &shapeit_chat::Endpoint,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, shapeit_chat::ChatError> {
        self.sent.lock().unwrap().push(body.clone());
        let mut replies = self.replies.lock().unwrap();
        if replies.is_empty() {
            return Err(shapeit_chat::ChatError::BadReply("script ran out".into()));
        }
        Ok(replies.remove(0))
    }
}

#[test]
fn without_a_model_the_chat_explains_how_to_set_it_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.get_by_label("No chat model yet");
    h.get_by_label("Open settings").click();
    h.run();
    assert!(h.state().settings_open);
    h.get_by_label("Chat model address");
}

#[test]
fn the_chat_proposes_what_the_model_asks_for() {
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.settings.chat.address = "http://localhost:1/v1".into();
    app.settings.chat.model = "test".into();
    let model = std::sync::Arc::new(ScriptedModel {
        replies: std::sync::Mutex::new(vec![
            json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "run",
                 "arguments": "{\"command\":\"model.sphere\",\"arguments\":{\"radius\":5}}"}}]}}]}),
            json!({"choices": [{"message": {"role": "assistant", "content": "Added a sphere, b2."}}]}),
        ]),
        sent: std::sync::Mutex::new(Vec::new()),
    });
    app.chat = chat::ChatPanel::with_transport(model.clone());
    app.chat.open = true;
    let mut h = harness(app);
    h.state_mut().workspace.change("Box", |d| {
        d.push(shapeit_document::Operation::Primitive {
            primitive: shapeit_core::Primitive::Box {
                size: [10.0, 10.0, 10.0],
            },
            at: [0.0, 0.0, 0.0],
        })
    });
    settle(&mut h);
    h.state_mut()
        .workspace
        .select(Some(shapeit_document::StepId(1)), false);
    h.get_by_label("Pin selection").click();
    h.run();
    h.state_mut().chat.set_input("add a ball");
    h.get_by_label("Send").click();
    h.step();
    h.step();
    h.state_mut().chat.wait();
    settle(&mut h);
    settle(&mut h);

    // The model saw the pinned selection and the tools; its change waits.
    let sent = model.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0]["messages"][1]["content"],
        "[selected: b1]\nadd a ball"
    );
    let tools: Vec<&str> = sent[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert!(
        tools.contains(&"run") && !tools.contains(&"accept"),
        "{tools:?}"
    );
    h.get_by_label("Added a sphere, b2.");
    h.get_by_label("Proposal from the chat");
    h.get_by_label("The chat proposes changes:");
    let workspace = &h.state().workspace;
    assert_eq!(workspace.document().steps.len(), 1);
    assert_eq!(
        workspace.proposal.as_ref().unwrap().author,
        shapeit_document::proposal::Author::Chat
    );
}

/// Starts a process that only waits, and is ready at once.
struct WaitingServer;

impl shapeit_chat::local::Launcher for WaitingServer {
    fn launch(
        &self,
        _: &shapeit_chat::local::LocalFiles,
        _: u16,
        _: &str,
    ) -> std::io::Result<std::process::Child> {
        let mut command = if cfg!(windows) {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", "ping -n 60 127.0.0.1 > NUL"]);
            c
        } else {
            let mut c = std::process::Command::new("sleep");
            c.arg("60");
            c
        };
        command
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    }
    fn ready(&self, _: u16) -> bool {
        true
    }
}

#[test]
fn without_an_address_the_chat_uses_the_local_model() {
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let local = shapeit_chat::local::LocalModel::with_launcher(
        shapeit_chat::local::LocalFiles {
            server: "llama-server".into(),
            model: "small-model.gguf".into(),
        },
        Box::new(WaitingServer),
        shapeit_chat::local::IDLE,
    );
    app.local_model = Some(Some(local.clone()));
    let model = std::sync::Arc::new(ScriptedModel {
        replies: std::sync::Mutex::new(vec![json!({"choices": [{"message":
            {"role": "assistant", "content": "Hello from here."}}]})]),
        sent: std::sync::Mutex::new(Vec::new()),
    });
    app.chat = chat::ChatPanel::with_transport(model.clone());
    app.chat.open = true;
    let mut h = harness(app);
    h.state_mut().start_closed = true;
    h.run();
    settle(&mut h);
    assert!(h.query_by_label("No chat model yet").is_none());
    h.get_by_label(
        "Local model, on this computer. It handles simple edits; \
         for complex ones connect a stronger model in the settings.",
    );
    h.state_mut().chat.set_input("hi");
    h.get_by_label("Send").click();
    h.step();
    h.step();
    h.state_mut().chat.wait();
    settle(&mut h);
    h.get_by_label("Hello from here.");
    let sent = model.sent.lock().unwrap().clone();
    assert_eq!(sent[0]["model"], "small-model");
    assert!(local.running(), "started by the message");
    drop(h);
    local.stop();
}

// ------------------------------------------------------------------- serve

/// A plain HTTP GET; returns the status line and the whole answer.
fn http_get(port: u16, target: &str, host: &str) -> (String, String) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let status = answer.lines().next().unwrap_or_default().to_owned();
    (status, answer)
}

type Socket = tungstenite::WebSocket<std::net::TcpStream>;

fn ws_connect(port: u16, path: &str, origin: Option<&str>) -> Result<Socket, String> {
    use tungstenite::client::IntoClientRequest;
    let mut request = format!("ws://127.0.0.1:{port}{path}")
        .into_client_request()
        .unwrap();
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("Origin", origin.parse().unwrap());
    }
    let stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    // A server that died must fail the test, not hang it.
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(120)))
        .unwrap();
    tungstenite::client(request, stream)
        .map(|(socket, _)| socket)
        .map_err(|e| e.to_string())
}

/// Reads until a tree arrives in which `found` holds, keeping the last frame.
fn wait_for_tree(
    socket: &mut Socket,
    frame: &mut Option<Vec<u8>>,
    found: impl Fn(&[serde_json::Value]) -> bool,
) -> Vec<serde_json::Value> {
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(120) {
        match socket.read().unwrap() {
            tungstenite::Message::Binary(bytes) => *frame = Some(bytes.to_vec()),
            tungstenite::Message::Text(text) => {
                let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                if value["t"] == "tree" {
                    let nodes = value["nodes"].as_array().unwrap().clone();
                    if found(&nodes) {
                        return nodes;
                    }
                }
            }
            _ => {}
        }
    }
    panic!("the tree never showed what was expected");
}

fn named<'a>(nodes: &'a [serde_json::Value], name: &str) -> Option<&'a serde_json::Value> {
    nodes.iter().find(|n| n["name"] == name)
}

fn click(socket: &mut Socket, node: &serde_json::Value) {
    let x = node["x"].as_f64().unwrap() + node["w"].as_f64().unwrap() / 2.0;
    let y = node["y"].as_f64().unwrap() + node["h"].as_f64().unwrap() / 2.0;
    for down in [true, false] {
        let message = serde_json::json!({"t": "button", "x": x, "y": y, "b": 0, "down": down});
        socket
            .send(tungstenite::Message::Text(message.to_string().into()))
            .unwrap();
    }
}

#[test]
fn serve_shows_the_window_in_a_browser_and_takes_its_input() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let dir = tempfile::tempdir().unwrap();
    let startup = Startup {
        paths: Some(Paths::portable_in(dir.path())),
        settings: Settings {
            language: "en".into(),
            ..Settings::default()
        },
        load_notice: None,
        software_render: false,
        measure: None,
        assets: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")),
        open: None,
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, address) = std::sync::mpsc::channel();
    let server = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            serve::serve(startup, serve::ServeOptions::default(), stop, |s| {
                ready.send((s.port, s.secret.clone())).unwrap();
            })
        })
    };
    let (port, secret) = match address.recv_timeout(std::time::Duration::from_secs(120)) {
        Ok(address) => address,
        // The server ended before it listened: say why.
        Err(e) => panic!("serve did not start ({e}): {:?}", server.join()),
    };
    let host = format!("127.0.0.1:{port}");

    // The page wants the secret and this server's own name.
    assert!(http_get(port, "/", &host).0.contains("403"));
    assert!(
        http_get(port, &format!("/?s={secret}"), "evil.example")
            .0
            .contains("403")
    );
    let (status, page) = http_get(port, &format!("/?s={secret}"), &host);
    assert!(status.contains("200"), "{status}");
    assert!(page.contains("Content-Security-Policy: default-src 'none'"));
    assert!(http_get(port, "/app.js", &host).0.contains("200"));

    // So does the socket, and no other site's page may open it.
    assert!(ws_connect(port, "/ws?s=wrong", None).is_err());
    assert!(
        ws_connect(
            port,
            &format!("/ws?s={secret}"),
            Some("http://evil.example")
        )
        .is_err()
    );
    let mut socket = ws_connect(
        port,
        &format!("/ws?s={secret}"),
        Some(&format!("http://127.0.0.1:{port}")),
    )
    .unwrap();
    let size = serde_json::json!({"t": "size", "w": 1024, "h": 1100, "dpr": 1});
    socket
        .send(tungstenite::Message::Text(size.to_string().into()))
        .unwrap();

    // Frames come at the browser's size, with the start card in the mirror.
    let mut frame = None;
    let nodes = wait_for_tree(&mut socket, &mut frame, |nodes| {
        named(nodes, "Start").is_some() && named(nodes, "File").is_some()
    });
    let started = std::time::Instant::now();
    while frame.as_ref().is_none_or(|f| {
        let decoder = png::Decoder::new(std::io::Cursor::new(f.clone()));
        decoder
            .read_info()
            .map(|r| (r.info().width, r.info().height) != (1024, 1100))
            .unwrap_or(true)
    }) && started.elapsed() < std::time::Duration::from_secs(60)
    {
        if let tungstenite::Message::Binary(bytes) = socket.read().unwrap() {
            frame = Some(bytes.to_vec());
        }
    }
    let decoder = png::Decoder::new(std::io::Cursor::new(frame.clone().unwrap()));
    let info = decoder.read_info().unwrap();
    assert_eq!((info.info().width, info.info().height), (1024, 1100));

    // A click in the picture opens the menu.
    click(&mut socket, named(&nodes, "File").unwrap());
    wait_for_tree(&mut socket, &mut frame, |nodes| {
        nodes
            .iter()
            .any(|n| n["name"].as_str().is_some_and(|s| s.starts_with("Save as")))
    });
    let escape = serde_json::json!({"t": "key", "key": "Escape", "code": "Escape", "down": true});
    socket
        .send(tungstenite::Message::Text(escape.to_string().into()))
        .unwrap();

    // Keys arrive by their place on the keyboard: Ctrl+, opens the settings.
    for down in [true, false] {
        let key = serde_json::json!({
            "t": "key", "key": ",", "code": "Comma", "down": down, "m": {"c": true}
        });
        socket
            .send(tungstenite::Message::Text(key.to_string().into()))
            .unwrap();
    }
    let nodes = wait_for_tree(&mut socket, &mut frame, |nodes| {
        named(nodes, "Chat model address").is_some()
    });
    // A mirror text field takes a new value, as a browser test types it.
    let field = nodes
        .iter()
        .find(|n| n["role"] == "textbox" && n["name"] == "Chat model address")
        .unwrap();
    let set = serde_json::json!({"t": "set", "id": field["id"], "s": "http://localhost:11434/v1"});
    socket
        .send(tungstenite::Message::Text(set.to_string().into()))
        .unwrap();
    wait_for_tree(&mut socket, &mut frame, |nodes| {
        nodes
            .iter()
            .any(|n| n["name"] == "Chat model address" && n["value"] == "http://localhost:11434/v1")
    });

    stop.store(true, Ordering::Relaxed);
    server.join().unwrap().unwrap();
}

#[test]
fn a_sketch_is_drawn_sized_and_left() {
    use crate::sketch_mode::{SketchAction, Tool};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    assert!(h.state().sketch.is_some());
    assert!(
        h.state().start_closed,
        "the start card is not left over the sketch"
    );
    h.get_by_label("Rectangle").click();
    h.run();
    assert_eq!(h.state().sketch.as_ref().unwrap().tool, Tool::Rectangle);
    // What the tool sends after two clicks, as the window runs it.
    h.state_mut().sketch_action(SketchAction::Run(
        "sketch.rectangle",
        serde_json::json!({"sketch": "s1", "corner": [0, 0], "opposite": [40, 20]}),
    ));
    settle(&mut h);
    h.get_by_label("Not fully defined");
    h.get_by_label_contains("degrees of freedom left");
    // A contradiction is refused and shown, the sketch unchanged.
    let steps = h.state().workspace.document().clone();
    h.state_mut().sketch_action(SketchAction::Run(
        "sketch.constrain",
        serde_json::json!({"sketch": "s1", "constraint": {"kind": "vertical", "line": "c5"}}),
    ));
    h.run();
    assert_eq!(*h.state().workspace.document(), steps);
    h.get_by_label_contains("contradict");
    // A dimension opens for its value; Enter applies what is typed.
    h.state_mut().sketch_action(SketchAction::Run(
        "sketch.dimension",
        serde_json::json!({"sketch": "s1", "measure": {"kind": "length", "line": "c5"}}),
    ));
    settle(&mut h);
    assert!(h.state().sketch.as_ref().unwrap().editing.is_some());
    h.state_mut()
        .sketch
        .as_mut()
        .unwrap()
        .editing
        .as_mut()
        .unwrap()
        .1 = "50".into();
    h.run();
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let value = match &h.state().workspace.document().steps[0].operation {
        shapeit_document::Operation::Sketch { sketch } => sketch.dimensions[0].value,
        _ => 0.0,
    };
    assert_eq!(value, 50.0);
    h.get_by_label("50");
    // One undo takes back the edit; Done leaves sketch mode.
    h.get_by_label("Done").click();
    h.run();
    assert!(h.state().sketch.is_none());
    h.get_by_label("Sketch 1").click();
    h.run();
    assert!(h.state().sketch.is_some());
    h.state_mut().run_command(&ctx, CommandId::Undo);
    settle(&mut h);
    let value = match &h.state().workspace.document().steps[0].operation {
        shapeit_document::Operation::Sketch { sketch } => sketch.dimensions[0].value,
        _ => 0.0,
    };
    assert_eq!(value, 40.0);
}

#[test]
fn a_sketch_is_extruded_from_the_window_as_one_step() {
    use crate::sketch_mode::SketchAction;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.state_mut().sketch_action(SketchAction::Run(
        "sketch.rectangle",
        serde_json::json!({"sketch": "s1", "corner": [0, 0], "opposite": [40, 20]}),
    ));
    settle(&mut h);
    h.get_by_label("Extrude").click();
    settle(&mut h);
    assert!(
        h.state().sketch.is_none(),
        "the sketch is left for the card"
    );
    let card = h.state().feature.as_ref().unwrap();
    let step = card.step.unwrap();
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    let volume = |h: &Harness<'static, ShapeItApp>| {
        h.state()
            .workspace
            .built
            .mass
            .values()
            .next()
            .unwrap()
            .volume
    };
    assert!((volume(&h) - 8000.0).abs() < 1.0, "{}", volume(&h));
    // A new distance replaces the same step.
    h.state_mut().feature.as_mut().unwrap().distance = "5".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 2);
    assert_eq!(h.state().workspace.document().steps[1].id, step);
    assert!((volume(&h) - 4000.0).abs() < 1.0, "{}", volume(&h));
    // A distance that cannot be swept is shown, and Done waits.
    h.state_mut().feature.as_mut().unwrap().distance = "0".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    assert!(
        h.state()
            .workspace
            .built
            .errors
            .iter()
            .any(|(id, _)| *id == step),
        "{:?}",
        h.state().workspace.built.errors
    );
    h.state_mut().feature.as_mut().unwrap().distance = "5".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    h.get_by_label("Done").click();
    settle(&mut h);
    assert!(h.state().feature.is_none());
    // One undo takes the whole extrusion back.
    h.state_mut().run_command(&ctx, CommandId::Undo);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    assert!(h.state().workspace.built.meshes.is_empty());
    // Cancel leaves nothing behind.
    h.state_mut().run_command(&ctx, CommandId::Revolve);
    settle(&mut h);
    assert!(h.state().feature.as_ref().unwrap().step.is_some());
    h.state_mut().run_command(&ctx, CommandId::Cancel);
    settle(&mut h);
    assert!(h.state().feature.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 1);
}

#[test]
fn the_select_tool_takes_over_from_a_drawing_tool() {
    use crate::sketch_mode::Tool;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.get_by_label("Rectangle").click();
    h.run();
    assert_eq!(h.state().sketch.as_ref().unwrap().tool, Tool::Rectangle);
    h.get_by_label("Select").click();
    h.run();
    assert_eq!(h.state().sketch.as_ref().unwrap().tool, Tool::Select);
}

#[test]
fn a_picked_edge_is_rounded_from_the_card() {
    use shapeit_document::commands::Part;

    let (mut h, _dir, _camera) = picking_scene();
    let ctx = h.ctx.clone();
    // Nothing picked: a notice, no card.
    h.state_mut().run_command(&ctx, CommandId::Fillet);
    assert!(h.state().feature.is_none());
    let workspace = &h.state().workspace;
    let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
    let long = (0..mesh.edges.len())
        .find(|&k| (crate::picking::edge_length(mesh, k).unwrap() - 40.0).abs() < 1e-3)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Edge(long))), false);
    h.state_mut().run_command(&ctx, CommandId::Fillet);
    settle(&mut h);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?}",
        h.state().workspace.built.errors
    );
    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&body].volume;
    let one = (1.0 - std::f64::consts::PI / 4.0) * 40.0;
    assert!(
        (12000.0 - volume(&h) - one).abs() < 0.1 * one,
        "{}",
        volume(&h)
    );
    h.state_mut().feature.as_mut().unwrap().distance = "2".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    assert!(
        (12000.0 - volume(&h) - 4.0 * one).abs() < 1.0,
        "{}",
        volume(&h)
    );
    assert_eq!(h.state().workspace.document().steps.len(), 2);
    h.get_by_label("Done").click();
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::Undo);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
}

#[test]
fn a_body_is_shelled_and_patterned_from_the_card() {
    use shapeit_document::commands::Part;

    let (mut h, _dir, _camera) = picking_scene();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Shell);
    assert!(h.state().feature.is_none(), "nothing picked: no card");
    let workspace = &h.state().workspace;
    let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
    // The top face: the one whose point is at z = 10.
    let top = (0..mesh.faces.len())
        .find(|&k| (crate::picking::face_point(mesh, k).unwrap()[2] - 10.0).abs() < 1e-6)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Face(top))), false);
    h.state_mut().run_command(&ctx, CommandId::Shell);
    settle(&mut h);
    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&body].volume;
    let walls = 40.0 * 30.0 * 10.0 - 36.0 * 26.0 * 8.0;
    assert!((volume(&h) - walls).abs() < 0.02 * walls, "{}", volume(&h));
    h.get_by_label("Done").click();
    settle(&mut h);

    h.state_mut().run_command(&ctx, CommandId::Pattern);
    settle(&mut h);
    {
        let card = h.state_mut().feature.as_mut().unwrap();
        card.distance = "50".into();
    }
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    assert!(
        (volume(&h) - 3.0 * walls).abs() < 0.03 * walls,
        "{}",
        volume(&h)
    );
    h.get_by_label("Done").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 3);
}

/// The faces a shell leaves open are clicked with its card up; a click into
/// an opening closes it again.
#[test]
fn a_shell_takes_its_open_faces_by_clicks() {
    use shapeit_render::glam::DVec3;

    let (mut h, _dir, _camera) = picking_scene();
    let ctx = h.ctx.clone();
    let &body = h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((body, shapeit_document::commands::Part::Body)), false);
    h.state_mut().run_command(&ctx, CommandId::Shell);
    settle(&mut h);
    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&body].volume;
    let near = |a: f64, b: f64| (a - b).abs() < 0.02 * b;
    let full = 40.0 * 30.0 * 10.0;
    assert!(near(volume(&h), full - 36.0 * 26.0 * 6.0), "closed cavity");
    assert!(h.query_by_label("Open faces: 0").is_some());

    let mesh = h.state().workspace.built.meshes[&body].clone();
    let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for p in &mesh.positions {
        let p = DVec3::from(p.map(f64::from));
        (lo, hi) = (lo.min(p), hi.max(p));
    }
    let middle = (lo + hi) / 2.0;
    let from_above = middle + DVec3::Z * 100.0;
    let click = |h: &mut Harness<'static, ShapeItApp>, from: DVec3, way: DVec3| {
        h.state_mut().toggle_opening_along(from, way);
        settle(h);
    };
    click(&mut h, from_above, -DVec3::Z);
    let cup = full - 36.0 * 26.0 * 8.0;
    assert!(near(volume(&h), cup), "{}", volume(&h));
    assert!(h.query_by_label("Open faces: 1").is_some());
    // The bottom too: a frame, seen through.
    click(&mut h, middle - DVec3::Z * 100.0, DVec3::Z);
    let frame = full - 36.0 * 26.0 * 10.0;
    assert!(near(volume(&h), frame), "{}", volume(&h));
    // Into the opening: the top is closed again.
    click(&mut h, from_above, -DVec3::Z);
    assert!(near(volume(&h), cup), "{}", volume(&h));
    h.get_by_label("Close all").click();
    settle(&mut h);
    assert!(near(volume(&h), full - 36.0 * 26.0 * 6.0));
    click(&mut h, from_above, -DVec3::Z);
    h.get_by_label("Done").click();
    settle(&mut h);
    assert!(near(volume(&h), cup));
    assert_eq!(h.state().workspace.document().steps.len(), 2);
}

#[test]
fn sizes_follow_the_units_and_show_the_gap_between_faces() {
    use shapeit_document::commands::Part;

    let (mut h, _dir, _camera) = picking_scene();
    let workspace = &h.state().workspace;
    let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
    let long = (0..mesh.edges.len())
        .find(|&k| (crate::picking::edge_length(mesh, k).unwrap() - 40.0).abs() < 1e-3)
        .unwrap();
    let face_at = |z: f64| {
        (0..mesh.faces.len())
            .find(|&k| (crate::picking::face_point(mesh, k).unwrap()[2] - z).abs() < 1e-6)
            .unwrap()
    };
    let (top, bottom) = (face_at(10.0), face_at(0.0));
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Edge(long))), false);
    h.state_mut().set_units(shapeit_document::Units::Cm);
    settle(&mut h);
    h.get_by_label(&format!("Body 1, edge e{long}: 4.00 cm"));
    // Units are part of the document: undo brings millimetres back.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Undo);
    settle(&mut h);
    assert_eq!(
        h.state().workspace.document().units,
        shapeit_document::Units::Mm
    );
    let workspace = &mut h.state_mut().workspace;
    workspace.pick_part(Some((body, Part::Face(top))), false);
    workspace.pick_part(Some((body, Part::Face(bottom))), true);
    h.run();
    h.get_by_label("Between them: 10.00 mm · 180.00°");
    let state = h.state();
    let m = state.workspace.measure(body, Part::Face(top)).unwrap();
    let tr = shapeit_i18n::Localizer::new(shapeit_i18n::Language::English);
    let sizes = crate::units::Sizes {
        units: shapeit_document::Units::Mm,
        decimals: 2,
        tr: &tr,
    };
    assert_eq!(
        sizes.of(&m),
        ["40.00 × 30.00 mm", "S 1200.00 mm²", "P 140.00 mm"]
    );
}

#[test]
fn a_size_is_changed_and_pinned_where_it_is_shown() {
    use crate::size_edit::{Target, editable};
    use crate::viewport::ViewportAction;
    use shapeit_document::commands::Part;

    let (mut h, _dir, _camera) = picking_scene();
    let (body, long) = {
        let workspace = &h.state().workspace;
        let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
        let long = (0..mesh.edges.len())
            .find(|&k| (crate::picking::edge_length(mesh, k).unwrap() - 40.0).abs() < 1e-3)
            .unwrap();
        (body, long)
    };
    let state = h.state();
    let m = state.workspace.measure(body, Part::Edge(long)).unwrap();
    let found = editable(state.workspace.document(), body, &m).unwrap();
    assert_eq!(
        found.target,
        Target::BoxSize {
            step: body,
            axis: 0
        }
    );
    assert!((found.value - 40.0).abs() < 1e-9);
    // The same change a double click and a typed value make.
    let ctx = h.ctx.clone();
    h.state_mut()
        .viewport_action(&ctx, ViewportAction::SetSize(found.target, 55.0));
    settle(&mut h);
    let made = h.state().workspace.document().steps[0].operation.clone();
    assert!(matches!(
        made,
        shapeit_document::Operation::Primitive {
            primitive: shapeit_core::Primitive::Box { size },
            ..
        } if (size[0] - 55.0).abs() < 1e-9
    ));
    // Pinned: the size stays on the model with nothing selected, follows
    // the change, and is not a step of the history.
    let steps = h.state().workspace.document().steps.len();
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Edge(long))), false);
    h.state_mut()
        .viewport_action(&ctx, ViewportAction::PinSizes);
    h.state_mut().workspace.pick_part(None, false);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().pins.len(), 1);
    assert_eq!(h.state().workspace.document().steps.len(), steps);
    h.get_by_label("55.00 mm");
    h.state_mut()
        .viewport_action(&ctx, ViewportAction::SetSize(found.target, 60.0));
    settle(&mut h);
    h.get_by_label("60.00 mm");
    h.state_mut()
        .viewport_action(&ctx, ViewportAction::UnpinAll);
    settle(&mut h);
    assert!(h.state().workspace.document().pins.is_empty());
}

/// The diameter of a hole cut by hand is typed in by its label too.
#[test]
fn the_diameter_of_any_round_wall_is_typed_by_its_label() {
    use crate::viewport::ViewportAction;
    use shapeit_core::measure::{FaceShape, Measure};
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let block = serde_json::json!({"size": [40, 40, 10]});
    add_step(&mut h, "model.box", block);
    let pin = serde_json::json!({"radius": 5, "height": 20, "at": [20, 20, -5]});
    add_step(&mut h, "model.cylinder", pin);
    let steps = h.state().workspace.document().steps.clone();
    let (body, pin) = (steps[0].id, steps[1].id);
    h.state_mut().workspace.change("cut", |d| {
        d.push(shapeit_document::Operation::Boolean {
            operation: shapeit_core::Boolean::Difference,
            target: body,
            tools: vec![pin],
            keep_tools: false,
        });
    });
    settle(&mut h);
    let wall = |h: &Harness<'_, ShapeItApp>| {
        let workspace = &h.state().workspace;
        let mesh = &workspace.built.meshes[&body];
        (0..mesh.faces.len())
            .find_map(|k| match workspace.measure(body, Part::Face(k))?.measure {
                Measure::Face {
                    shape: FaceShape::Cylinder { radius, .. },
                    ..
                } => Some((Part::Face(k), radius)),
                _ => None,
            })
            .unwrap()
    };
    let (part, radius) = wall(&h);
    assert!((radius - 5.0).abs() < 1e-6);
    let found = crate::handles::wall_size(&h.state().workspace, body, part).unwrap();
    assert!((found.value - 10.0).abs() < 1e-6);
    let ctx = h.ctx.clone();
    h.state_mut()
        .viewport_action(&ctx, ViewportAction::SetSize(found.target, 14.0));
    settle(&mut h);
    assert!((wall(&h).1 - 7.0).abs() < 1e-3, "{}", wall(&h).1);
}

/// Plan Д-39: dragging a face's arrow 10 mm makes the same document as the
/// command; Esc leaves no step; undo removes the one step.
#[test]
fn a_face_arrow_dragged_10_mm_pulls_the_face_like_the_command() {
    use crate::picking::View;
    use shapeit_core::measure::{FaceShape, Measure};
    use shapeit_document::commands::Part;
    use shapeit_render::glam::{DVec2, DVec3};

    let (mut h, _dir, camera) = picking_scene();
    h.state_mut().viewport.camera = camera;
    let (body, top) = {
        let workspace = &h.state().workspace;
        let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
        let top = (0..mesh.faces.len())
            .find(|&k| {
                matches!(
                    workspace.measure(body, Part::Face(k)).map(|m| m.measure),
                    Some(Measure::Face { shape: FaceShape::Plane { normal, .. }, .. })
                        if normal[2] > 0.99
                )
            })
            .unwrap();
        (body, top)
    };
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Face(top))), false);
    settle(&mut h);
    let steps = h.state().workspace.document().steps.len();
    let handles = crate::handles::of_selection(&h.state().workspace);
    assert_eq!(handles.len(), 1);
    let handle = handles[0].clone();

    // Where the grip is, and where the pointer must go for 10 mm more.
    let rect = h.state().viewport.last.as_ref().unwrap().0;
    let camera = h.state().viewport.camera;
    let view = View {
        camera: &camera,
        width: f64::from(rect.width()),
        height: f64::from(rect.height()),
    };
    let screen = |p: DVec3| {
        view.project(p)
            .map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
    };
    let (_, tip) = crate::handles::on_screen(&handle, Default::default(), &screen).unwrap();
    let local = |p: egui::Pos2| {
        let d = p - rect.center();
        DVec2::new(f64::from(d.x), f64::from(d.y))
    };
    let (o, d) = view.ray_of(local(tip));
    let t = crate::handles::along(&handle, o, d).unwrap();
    let to = screen(handle.origin + handle.direction * (t + 10.0)).unwrap();

    let press = |h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2, pressed: bool| {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
    };
    let drag = |h: &mut Harness<'static, ShapeItApp>, cancel: bool| {
        h.event(egui::Event::PointerMoved(tip));
        h.step();
        press(h, tip, true);
        h.step();
        for k in 1..=5 {
            let at = tip + (to - tip) * (k as f32 / 5.0);
            h.event(egui::Event::PointerMoved(at));
            h.step();
            let ctx = h.ctx.clone();
            h.state_mut().workspace.wait(&ctx);
        }
        if cancel {
            h.key_press(egui::Key::Escape);
            h.step();
        }
        press(h, to, false);
        settle(h);
    };

    // Esc: nothing changes.
    drag(&mut h, true);
    assert_eq!(h.state().workspace.document().steps.len(), steps);
    assert!(h.state().feature.is_none());

    // A drag: one step, the same as the command.
    drag(&mut h, false);
    let document = h.state().workspace.document().clone();
    assert_eq!(document.steps.len(), steps + 1);
    let mut expected = h.state().workspace.document().clone();
    expected.steps.pop();
    let command = shapeit_document::commands::command(
        &expected,
        "model.push_pull",
        &serde_json::json!({
            "body": format!("b{}", body.0),
            "at": handle.origin.to_array(),
            "distance": 10.0,
        }),
    )
    .unwrap();
    assert_eq!(
        document.steps.last().map(|s| &s.operation),
        Some(&command.operation)
    );
    let volume = h
        .state()
        .workspace
        .built
        .bodies
        .get(&body)
        .map(|b| b.mass_properties(0.05).volume)
        .unwrap_or(0.0);
    assert!((volume - 40.0 * 30.0 * 20.0).abs() < 1.0, "{volume}");

    // Undo takes the drag back in one step.
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), steps);
}

/// A drag whose operation fails leaves the card open with the error and no
/// step in the history once it is cancelled.
#[test]
fn a_failed_drag_keeps_its_card_open() {
    use crate::viewport::{HandleEvent, ViewportAction};
    use shapeit_document::commands::Part;

    let (mut h, _dir, _camera) = picking_scene();
    let (body, long) = {
        let workspace = &h.state().workspace;
        let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
        let long = (0..mesh.edges.len())
            .find(|&k| (crate::picking::edge_length(mesh, k).unwrap() - 40.0).abs() < 1e-3)
            .unwrap();
        (body, long)
    };
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Edge(long))), false);
    settle(&mut h);
    let steps = h.state().workspace.document().steps.len();
    let grip = crate::handles::of_selection(&h.state().workspace)
        .first()
        .map(|g| g.grip.clone())
        .unwrap();
    let ctx = h.ctx.clone();
    // A radius far larger than the box.
    for event in [
        HandleEvent::Start(grip),
        HandleEvent::Drag(400.0),
        HandleEvent::End,
    ] {
        h.state_mut()
            .viewport_action(&ctx, ViewportAction::Handle(event));
    }
    settle(&mut h);
    settle(&mut h);
    assert!(h.state().feature.is_some());
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Cancel);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), steps);
}

#[test]
fn a_hole_is_drilled_into_the_selected_face() {
    use shapeit_commands::CommandId;
    use shapeit_core::measure::{FaceShape, Measure};
    use shapeit_document::commands::Part;

    let (mut h, _dir, _camera) = picking_scene();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Hole);
    assert!(h.state().feature.is_none(), "no face: no card");
    let (body, top) = {
        let workspace = &h.state().workspace;
        let (&body, mesh) = workspace.built.meshes.iter().next().unwrap();
        let top = (0..mesh.faces.len())
            .find(|&k| {
                matches!(
                    workspace.measure(body, Part::Face(k)).map(|m| m.measure),
                    Some(Measure::Face { shape: FaceShape::Plane { normal, .. }, .. })
                        if normal[2] > 0.99
                )
            })
            .unwrap();
        (body, top)
    };
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Face(top))), false);
    h.state_mut().run_command(&ctx, CommandId::Hole);
    settle(&mut h);
    let volume = h.state().workspace.built.mass[&body].volume;
    let expected = 40.0 * 30.0 * 10.0 - std::f64::consts::PI * 9.0 * 10.0;
    assert!((volume - expected).abs() < 5.0, "{volume}");
    assert!(matches!(
        h.state()
            .workspace
            .document()
            .steps
            .last()
            .map(|s| &s.operation),
        Some(shapeit_document::Operation::Hole { .. })
    ));
}

#[test]
fn a_sweep_and_a_loft_are_made_from_the_model_menu() {
    use serde_json::json;
    use shapeit_commands::CommandId;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    };
    run(&mut h, "sketch.new", json!({}));
    run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "s1", "corner": [-5, -5], "opposite": [5, 5]}),
    );
    run(&mut h, "sketch.new", json!({"plane": "xz"}));
    run(
        &mut h,
        "sketch.polyline",
        json!({"sketch": "s2", "points": [[0, 0], [0, 40], [40, 40]]}),
    );
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::Sweep);
    settle(&mut h);
    let card = h.state().feature.as_ref().unwrap();
    assert_eq!(card.sketch.0, 1);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let swept = h.state().workspace.document().steps.last().unwrap().id;
    let volume = h.state().workspace.built.mass[&swept].volume;
    assert!((volume - 8_000.0).abs() < 5.0, "{volume}");

    // A smaller square higher up: a loft from it to the first.
    run(&mut h, "sketch.new", json!({"origin": [0, 0, -30]}));
    let top = h.state().workspace.document().steps.last().unwrap().id.0;
    run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": format!("s{top}"), "corner": [-2, -2], "opposite": [2, 2]}),
    );
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::Loft);
    settle(&mut h);
    let card = h.state_mut().feature.as_mut().unwrap();
    // Sections offered: s1 (a plane) and s2 (the path, also a plane).
    if let crate::feature_card::Kind::Loft { sections, .. } = &mut card.kind {
        *sections = vec![shapeit_document::StepId(1)];
    }
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let lofted = h.state().workspace.document().steps.last().unwrap().id;
    let volume = h.state().workspace.built.mass[&lofted].volume;
    let expected = 30.0 / 3.0 * (100.0 + 16.0 + 40.0);
    assert!((volume - expected).abs() < 5.0, "{volume}");
}

#[test]
fn a_lesson_moves_on_as_its_steps_are_done_and_remembers_where_it_was() {
    use serde_json::json;
    use shapeit_commands::CommandId;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Lessons);
    settle(&mut h);
    assert!(h.state().lessons_open);
    let first = h
        .state_mut()
        .lessons()
        .iter()
        .position(|l| l.id == "first-part")
        .unwrap();
    h.state_mut().start_lesson(first, false);
    settle(&mut h);
    h.get_by_label("Step 1 of 4");
    assert_eq!(h.state().lesson_highlight().as_deref(), Some("sketch.new"));

    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
        settle(h);
    };
    run(&mut h, "sketch.new", json!({}));
    h.get_by_label("Step 2 of 4");
    // Stopped and started again: it goes on from step 2.
    h.get_by_label("Stop").click();
    settle(&mut h);
    assert!(h.state().lesson.is_none());
    assert_eq!(h.state().settings.lessons["first-part"].step, 1);
    h.state_mut().start_lesson(first, false);
    settle(&mut h);
    h.get_by_label("Step 2 of 4");
    run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "s1", "corner": [0, 0], "opposite": [40, 20]}),
    );
    run(
        &mut h,
        "model.extrude",
        json!({"sketch": "s1", "distance": 10}),
    );
    h.get_by_label("Step 4 of 4");
    run(
        &mut h,
        "model.fillet",
        json!({"body": "b2", "edges": [[20, 0, 10]], "radius": 3}),
    );
    h.get_by_label("Lesson passed. Well done!");
    assert!(h.state().settings.lessons["first-part"].passed);

    // Navigation: the camera's own moves finish its steps.
    let nav = h
        .state_mut()
        .lessons()
        .iter()
        .position(|l| l.id == "navigation")
        .unwrap();
    h.state_mut().start_lesson(nav, true);
    settle(&mut h);
    h.state_mut().viewport.camera.yaw += 0.3;
    settle(&mut h);
    h.get_by_label("Step 2 of 4");
    h.state_mut().viewport.camera.distance *= 0.8;
    settle(&mut h);
    h.get_by_label("Step 3 of 4");
    h.state_mut().viewport.camera.target.x += 5.0;
    settle(&mut h);
    h.get_by_label("Step 4 of 4");
    h.state_mut().run_command(&ctx, CommandId::ViewTop);
    settle(&mut h);
    h.get_by_label("Lesson passed. Well done!");
}

#[test]
fn a_key_preset_moves_shortcuts_and_mouse_drags() {
    use shapeit_render::camera::{Camera, StandardView};

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Close").click();
    h.run();
    h.state_mut().settings.preset = "solidworks".into();
    h.run();
    assert_eq!(
        h.state().viewport.navigation,
        shapeit_commands::Preset::SolidWorks.navigation()
    );
    // Ctrl+5 is Top there; plain 5 no longer switches the projection.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num5);
    h.run();
    let mut top = Camera::default();
    top.set_view(StandardView::Top);
    assert_eq!(h.state().viewport.camera.pitch, top.pitch);
    let projection = h.state().viewport.camera.projection;
    h.key_press(Key::Num5);
    h.run();
    assert_eq!(h.state().viewport.camera.projection, projection);
    // The menu shows the preset's key.
    h.get_by_label("View").click();
    h.run();
    // Ctrl+5, or ⌘5 on macOS.
    assert!(
        h.query_by_label_contains("Ctrl+5").is_some() || h.query_by_label_contains("⌘5").is_some()
    );
}

#[test]
fn a_body_is_copied_scaled_split_and_cut_through_from_the_model_menu() {
    use serde_json::json;
    use shapeit_commands::CommandId;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    };
    run(&mut h, "model.box", json!({"size": [20, 20, 10]}));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    let volume = |h: &Harness<'static, ShapeItApp>, id| h.state().workspace.built.mass[&id].volume;
    let apply = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut()
            .feature_action(crate::feature_card::CardAction::Apply);
        settle(h);
        assert!(
            h.state().workspace.built.errors.is_empty(),
            "{:?} {:?}",
            h.state().workspace.built.errors,
            h.state()
                .workspace
                .document()
                .steps
                .iter()
                .rev()
                .take(2)
                .map(|s| &s.operation)
                .collect::<Vec<_>>()
        );
        h.state().workspace.document().steps.last().unwrap().id
    };

    // A copy beside it.
    h.state_mut().workspace.select(Some(block), false);
    h.state_mut().run_command(&ctx, CommandId::Copy);
    settle(&mut h);
    let copy = apply(&mut h);
    assert_eq!(h.state().workspace.built.mass.len(), 2);
    let (min, _) = {
        let m = &h.state().workspace.built.mass[&copy];
        (m.min, m.max)
    };
    assert!(min[0] > 20.0, "{min:?}");
    // Copying again goes on along the same row: the block the next place
    // past its copy, the copy one step further.
    let card = h.state().feature.as_ref();
    assert!(card.is_none());
    for (body, times) in [(block, 2.0), (copy, 1.0)] {
        h.state_mut().workspace.select(Some(body), false);
        h.state_mut().run_command(&ctx, CommandId::Copy);
        settle(&mut h);
        let card = h.state().feature.as_ref().unwrap();
        assert_eq!(card.world_axis, 0);
        let step = card.distance.parse::<f64>().unwrap() / times;
        assert!((step - min[0]).abs() < 1e-6, "{body:?} {step} {min:?}");
        h.state_mut()
            .feature_action(crate::feature_card::CardAction::Cancel);
        settle(&mut h);
    }

    // The copy twice as large.
    h.state_mut().workspace.select(Some(copy), false);
    h.state_mut().run_command(&ctx, CommandId::Scale);
    settle(&mut h);
    h.state_mut().feature.as_mut().unwrap().factor = "2".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    apply(&mut h);
    assert!((volume(&h, copy) - 32_000.0).abs() < 5.0);

    // The block cut across its height: two halves.
    h.state_mut().workspace.select(Some(block), false);
    h.state_mut().run_command(&ctx, CommandId::Split);
    settle(&mut h);
    let half = apply(&mut h);
    assert!((volume(&h, block) - 2000.0).abs() < 5.0);
    assert!((volume(&h, half) - 2000.0).abs() < 5.0);

    // A round hole right through the lower half.
    run(
        &mut h,
        "sketch.new",
        json!({"origin": [0, 0, 5], "normal": [0, 0, 1], "face": format!("b{}.f1", half.0)}),
    );
    let sketch = h.state().workspace.document().steps.last().unwrap().id.0;
    run(
        &mut h,
        "sketch.circle",
        json!({"sketch": format!("s{sketch}"), "center": [10, 10], "radius": 3}),
    );
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::Extrude);
    settle(&mut h);
    let card = h.state_mut().feature.as_mut().unwrap();
    card.through = true;
    card.combine = shapeit_document::features::Combine::Cut;
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    apply(&mut h);
    // The sketch is on the lower half's face: the cut is that body's.
    let hole = 9.0 * std::f64::consts::PI * 5.0;
    assert!((volume(&h, half) - (2000.0 - hole)).abs() < 10.0);
    assert!((volume(&h, block) - 2000.0).abs() < 5.0);
}

/// Plan Д-39: dragging the vertical ring a quarter turn turns the body
/// 90° round its centre, the same as the command.
#[test]
fn a_ring_dragged_a_quarter_turn_rotates_the_body_like_the_command() {
    use crate::picking::View;
    use shapeit_render::glam::{DVec2, DVec3};

    let (mut h, _dir, camera) = picking_scene();
    h.state_mut().viewport.camera = camera;
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(Some(body), false);
    settle(&mut h);
    // The rings come with the tool that turns.
    h.state_mut().viewport.body_tool = Some((CommandId::RotateBody, body));
    h.run_steps(2);
    let steps = h.state().workspace.document().steps.len();
    let handles = crate::handles::of_selection(&h.state().workspace);
    assert_eq!(
        handles.len(),
        7,
        "three arrows, three rings and a scale grip"
    );
    let ring = handles
        .iter()
        .find(|x| x.ring && x.direction.z > 0.9)
        .unwrap()
        .clone();

    let rect = h.state().viewport.last.as_ref().unwrap().0;
    let camera = h.state().viewport.camera;
    let view = View {
        camera: &camera,
        width: f64::from(rect.width()),
        height: f64::from(rect.height()),
    };
    let screen = |p: DVec3| {
        view.project(p)
            .map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
    };
    let (_, grip) = crate::handles::ring_on_screen(&ring, Default::default(), &screen).unwrap();
    // Points round the ring from the grip on, a quarter turn further.
    let local = |p: egui::Pos2| {
        let d = p - rect.center();
        DVec2::new(f64::from(d.x), f64::from(d.y))
    };
    let (o, d) = view.ray_of(local(grip));
    let start = crate::handles::turn(&ring, o, d).unwrap();
    let mut path = Vec::new();
    for k in 1..=9 {
        let mut turned = ring.clone();
        turned.turned = start - 45.0 + f64::from(k) * 10.0;
        let (_, at) = crate::handles::ring_on_screen(&turned, Default::default(), &screen).unwrap();
        path.push(at);
    }
    let press = |h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2, pressed: bool| {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
    };
    h.event(egui::Event::PointerMoved(grip));
    h.step();
    press(&mut h, grip, true);
    h.step();
    for at in &path {
        h.event(egui::Event::PointerMoved(*at));
        h.step();
        let ctx = h.ctx.clone();
        h.state_mut().workspace.wait(&ctx);
    }
    press(&mut h, *path.last().unwrap(), false);
    settle(&mut h);

    let document = h.state().workspace.document();
    assert_eq!(document.steps.len(), steps + 1);
    match &document.steps.last().unwrap().operation {
        shapeit_document::Operation::Rotate {
            degrees,
            axis,
            about,
            ..
        } => {
            assert!((degrees - 90.0).abs() < 1e-9, "{degrees}");
            assert_eq!(*axis, [0.0, 0.0, 1.0]);
            assert!((DVec3::from(*about) - ring.origin).length() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
}

/// Plan phase 4: a primitive takes two clicks — the menu item, then a
/// point on the grid, where its base centre goes.
#[test]
fn a_primitive_is_put_where_the_grid_is_clicked() {
    use crate::picking::View;
    use shapeit_commands::CommandId;
    use shapeit_render::glam::DVec3;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.get_by_label("Close").click();
    h.run();
    h.state_mut().run_command(&ctx, CommandId::AddCylinder);
    h.run();
    let rect = h.state().viewport.last.as_ref().unwrap().0;
    let camera = h.state().viewport.camera;
    let view = View {
        camera: &camera,
        width: f64::from(rect.width()),
        height: f64::from(rect.height()),
    };
    let at = view
        .project(DVec3::new(30.0, -20.0, 0.0))
        .map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
        .unwrap();
    h.event(egui::Event::PointerMoved(at));
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        h.step();
    }
    settle(&mut h);
    assert!(h.state().viewport.placing.is_none());
    match &h.state().workspace.document().steps[0].operation {
        shapeit_document::Operation::Primitive { at, .. } => {
            // On the 1 mm grid, within a step of the point (the pointer is
            // a whole pixel).
            assert!(
                (at[0] - 30.0).abs() <= 1.0 && (at[1] + 20.0).abs() <= 1.0,
                "{at:?}"
            );
            assert!(at[0].fract() == 0.0 && at[1].fract() == 0.0, "{at:?}");
            assert_eq!(at[2], 0.0);
        }
        other => panic!("{other:?}"),
    }
    // Esc leaves nothing.
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.state().viewport.placing.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 1);
}

#[test]
fn a_construction_plane_from_the_menu_takes_a_sketch_and_can_be_deleted() {
    use shapeit_commands::CommandId;
    use shapeit_document::Operation;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Close").click();
    settle(&mut h);
    let ctx = h.ctx.clone();
    // Nothing selected: a plane 20 mm above XY.
    h.state_mut()
        .run_command(&ctx, CommandId::ConstructionPlane);
    settle(&mut h);
    h.get_by_label("Construction plane");
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let plane = h.state().workspace.document().steps[0].id;
    match &h.state().workspace.document().steps[0].operation {
        Operation::Plane { plane } => assert!((plane.origin[2] - 20.0).abs() < 1e-9),
        other => panic!("{other:?}"),
    }
    // It is listed; its menu opens a sketch on it.
    let name = format!("Plane d{}", plane.0);
    let at = h.get_by_label(&name).rect().center();
    right_click(&mut h, at);
    h.get_all_by_label("Sketch").last().unwrap().click();
    settle(&mut h);
    assert!(h.state().sketch.is_some());
    match &h.state().workspace.document().steps[1].operation {
        Operation::Sketch { sketch } => assert!((sketch.plane.origin[2] - 20.0).abs() < 1e-9),
        other => panic!("{other:?}"),
    }
    h.state_mut().sketch_cancel();
    settle(&mut h);
    // An upright axis.
    h.state_mut().run_command(&ctx, CommandId::ConstructionAxis);
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    assert_eq!(
        shapeit_document::datums::live(h.state().workspace.document()).len(),
        2
    );
    // Deleting the plane leaves the axis, with no rebuild error.
    // From the menu of its row in the list of objects.
    let plane = shapeit_document::datums::live(h.state().workspace.document())[0].0;
    let name = h.state().object_name(plane);
    let at = h.get_by_label(&name).rect().center();
    right_click(&mut h, at);
    h.get_by_label("Delete").click();
    settle(&mut h);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    let left = shapeit_document::datums::live(h.state().workspace.document());
    assert_eq!(left.len(), 1);
    assert!(matches!(left[0].1, Operation::Axis { .. }));
}

#[test]
fn faces_are_offset_drafted_and_a_hole_deleted_from_the_model_menu() {
    use serde_json::json;
    use shapeit_commands::CommandId;
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    };
    run(&mut h, "model.box", json!({"size": [40, 40, 10]}));
    let block = h.state().workspace.document().steps[0].id;
    let id = format!("b{}", block.0);
    run(
        &mut h,
        "model.hole",
        json!({"body": id, "at": [20, 20, 10], "diameter": 10}),
    );
    settle(&mut h);
    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&block].volume;
    let face_at = |h: &Harness<'static, ShapeItApp>, at: [f64; 3]| {
        let body = &h.state().workspace.built.bodies[&block];
        body.face_near(at).unwrap().0
    };
    let apply = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut()
            .feature_action(crate::feature_card::CardAction::Apply);
        settle(h);
        assert!(
            h.state().workspace.built.errors.is_empty(),
            "{:?} {:?}",
            h.state().workspace.built.errors,
            h.state().feature.as_ref().map(|c| c.command())
        );
    };
    let holed = volume(&h);

    // Nothing selected: a notice, no card.
    h.state_mut().run_command(&ctx, CommandId::OffsetFaces);
    assert!(h.state().feature.is_none());

    // The hole's wall 1 mm in: a narrower hole.
    let wall = face_at(&h, [25.0, 20.0, 5.0]);
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Face(wall))), false);
    h.state_mut().run_command(&ctx, CommandId::OffsetFaces);
    settle(&mut h);
    h.get_by_label("Offset faces");
    apply(&mut h);
    assert!(volume(&h) > holed + 50.0, "{}", volume(&h));

    // Undone; then the hole deleted. (After a boolean the body may be a
    // mesh, whose round faces are no longer known as round.)
    h.state_mut().workspace.undo();
    settle(&mut h);
    let wall = face_at(&h, [25.0, 20.0, 5.0]);
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Face(wall))), false);
    h.state_mut().run_command(&ctx, CommandId::DeleteFaces);
    settle(&mut h);
    apply(&mut h);
    assert!((volume(&h) - 16_000.0).abs() < 3.0, "{}", volume(&h));

    // A side drafted 3° about its bottom edge.
    let side = face_at(&h, [40.0, 20.0, 5.0]);
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Face(side))), false);
    h.state_mut().run_command(&ctx, CommandId::Draft);
    settle(&mut h);
    apply(&mut h);
    let wedge = 0.5 * 10.0 * 10.0 * 3f64.to_radians().tan() * 40.0;
    assert!(
        (volume(&h) - (16_000.0 - wedge)).abs() < 3.0,
        "{}",
        volume(&h)
    );
}

#[test]
fn a_scale_grip_and_a_hole_radius_grip_drive_their_cards() {
    use crate::handles::Grip;
    use crate::viewport::HandleEvent;
    use serde_json::json;
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    };
    run(&mut h, "model.box", json!({"size": [40, 40, 10]}));
    let block = h.state().workspace.document().steps[0].id;
    run(
        &mut h,
        "model.hole",
        json!({"body": format!("b{}", block.0), "at": [20, 20, 10], "diameter": 10}),
    );
    settle(&mut h);
    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&block].volume;
    let drag = |h: &mut Harness<'static, ShapeItApp>, grip: Grip, by: f64| {
        h.state_mut().handle_event(HandleEvent::Start(grip));
        h.state_mut().handle_event(HandleEvent::Drag(by));
        settle(h);
        h.state_mut().handle_event(HandleEvent::End);
        settle(h);
        h.step();
        settle(h);
        assert!(h.state().feature.is_none(), "the card closes on release");
        assert!(
            h.state().workspace.built.errors.is_empty(),
            "{:?} {:?}",
            h.state().workspace.built.errors,
            h.state()
                .workspace
                .document()
                .steps
                .iter()
                .rev()
                .take(2)
                .map(|s| &s.operation)
                .collect::<Vec<_>>()
        );
    };
    let holed = volume(&h);

    // The hole's wall: one arrow, into the hole.
    let wall = h.state().workspace.built.bodies[&block]
        .face_near([25.0, 20.0, 5.0])
        .unwrap()
        .0;
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Face(wall))), false);
    let handles = crate::handles::of_selection(&h.state().workspace);
    // The radius arrow and two arrows that carry the hole.
    assert_eq!(handles.len(), 3);
    let handle = handles[0].clone();
    let towards_axis =
        shapeit_render::glam::DVec3::new(20.0, 20.0, handle.origin.z) - handle.origin;
    assert!(handle.direction.dot(towards_axis) > 0.0);
    // 1 mm in: radius 4.
    drag(&mut h, handle.grip, 1.0);
    let want = 16_000.0 - std::f64::consts::PI * 16.0 * 10.0;
    assert!((volume(&h) - want).abs() < 3.0, "{} {holed}", volume(&h));

    // The scale grip at the box's top corner: dragged its own reach, the
    // body is twice as large.
    h.state_mut().workspace.select(Some(block), false);
    let handles = crate::handles::of_selection(&h.state().workspace);
    let scale = handles
        .iter()
        .find(|x| matches!(x.grip, Grip::Scale { .. }))
        .unwrap()
        .clone();
    let Grip::Scale { reach, .. } = scale.grip else {
        unreachable!()
    };
    let before = volume(&h);
    let grip = scale.grip.clone();
    drag(&mut h, scale.grip, reach);
    assert!(
        (volume(&h) - before * 8.0).abs() < before * 0.01,
        "{}",
        volume(&h)
    );
    // Back by the reach halves, however far the pointer goes on.
    assert_eq!(grip.factor(-reach), Some(0.5));
    assert!(grip.factor(-3.0 * reach).unwrap() > 0.2);

    // Scaling alone brings a grip for each axis and pair of them: the one of
    // X doubles the width and leaves the rest.
    h.state_mut().workspace.select(Some(block), false);
    let shown = crate::handles::shown(
        &h.state().workspace,
        true,
        Some(shapeit_commands::CommandId::Scale),
    );
    assert_eq!(shown.len(), 7);
    let (x, reach) = shown
        .iter()
        .find_map(|g| match g.grip {
            Grip::Scale {
                axes: [true, false, false],
                reach,
                ..
            } => Some((g.grip.clone(), reach)),
            _ => None,
        })
        .unwrap();
    let size = |h: &Harness<'static, ShapeItApp>| {
        let m = h.state().workspace.built.mass[&block];
        [0, 1, 2].map(|i| m.max[i] - m.min[i])
    };
    let before = size(&h);
    // The card of the scale tool starts at one, which is no step, and the
    // grip taken then makes one step, not two.
    let steps = |h: &Harness<'static, ShapeItApp>| h.state().workspace.document().steps.len();
    let had = steps(&h);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, shapeit_commands::CommandId::Scale);
    settle(&mut h);
    assert!(h.state().feature.is_some());
    assert_eq!(steps(&h), had);
    drag(&mut h, x, reach);
    assert_eq!(steps(&h), had + 1);
    let after = size(&h);
    assert!((after[0] - before[0] * 2.0).abs() < 0.1, "{after:?}");
    assert!((after[1] - before[1]).abs() < 0.1, "{after:?}");
    assert!((after[2] - before[2]).abs() < 0.1, "{after:?}");
}

#[test]
fn brackets_walk_the_faces_of_the_selected_body() {
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Close").click();
    settle(&mut h);
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [10, 10, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.select(Some(block), false);
    h.step();
    let face = |h: &Harness<'static, ShapeItApp>| match h.state().workspace.parts.as_slice() {
        [(_, Part::Face(k))] => Some(*k),
        _ => None,
    };
    h.key_press(egui::Key::CloseBracket);
    h.step();
    assert_eq!(face(&h), Some(0));
    h.key_press(egui::Key::CloseBracket);
    h.step();
    assert_eq!(face(&h), Some(1));
    h.key_press(egui::Key::OpenBracket);
    h.step();
    assert_eq!(face(&h), Some(0));
    // Back from the first face to the last of six.
    h.key_press(egui::Key::OpenBracket);
    h.step();
    assert_eq!(face(&h), Some(5));
}

#[test]
fn an_edge_grip_rounds_one_way_and_chamfers_the_other_and_push_pull_and_move_are_in_the_menu() {
    use crate::handles::Grip;
    use crate::viewport::HandleEvent;
    use shapeit_commands::CommandId;
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [20, 20, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&block].volume;
    let apply = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut()
            .feature_action(crate::feature_card::CardAction::Apply);
        settle(h);
        assert!(
            h.state().workspace.built.errors.is_empty(),
            "{:?} {:?}",
            h.state().workspace.built.errors,
            h.state()
                .workspace
                .document()
                .steps
                .iter()
                .rev()
                .take(2)
                .map(|s| &s.operation)
                .collect::<Vec<_>>()
        );
    };

    // An edge has one grip: out of the body it cuts a 2 mm chamfer along
    // the 20 mm edge.
    let edge = (0..12)
        .find(|&k| {
            let m = h.state().workspace.measure(block, Part::Edge(k));
            matches!(m.map(|m| m.measure), Some(shapeit_core::measure::Measure::Edge { length, .. }) if (length - 20.0).abs() < 1e-6)
        })
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Edge(edge))), false);
    let handles = crate::handles::of_selection(&h.state().workspace);
    assert_eq!(handles.len(), 1);
    let grip = handles[0].grip.clone();
    assert!(matches!(grip, Grip::Fillet { .. }));
    let before = volume(&h);
    h.state_mut().handle_event(HandleEvent::Start(grip));
    // In first, a rounding; then back out past the edge.
    h.state_mut().handle_event(HandleEvent::Drag(3.0));
    settle(&mut h);
    h.state_mut().handle_event(HandleEvent::Drag(-2.0));
    settle(&mut h);
    h.state_mut().handle_event(HandleEvent::End);
    settle(&mut h);
    h.step();
    settle(&mut h);
    assert!(
        h.state().feature.is_none(),
        "{:?} {}",
        h.state().workspace.built.errors,
        h.state().workspace.built.faceted.contains(&block)
    );
    assert!(
        (before - volume(&h) - 0.5 * 2.0 * 2.0 * 20.0).abs() < 0.5,
        "{}",
        volume(&h)
    );
    let before_menu = volume(&h);
    // The top face pulled 5 mm from the menu.
    h.state_mut().workspace.pick_part(None, false);
    h.state_mut().run_command(&ctx, CommandId::PushPull);
    let needs = h.state().tr.tr("feature-needs-flat-face");
    assert!(h.state().notices.contains(&needs));
    let top = h.state().workspace.built.bodies[&block]
        .face_near([10.0, 10.0, 10.0])
        .unwrap()
        .0;
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Face(top))), false);
    h.state_mut().run_command(&ctx, CommandId::PushPull);
    settle(&mut h);
    let needs = h.state().tr.tr("feature-needs-flat-face");
    assert!(!h.state().notices.contains(&needs));
    apply(&mut h);
    assert!(
        (volume(&h) - (before_menu + 2000.0)).abs() < 1.0,
        "{}",
        volume(&h)
    );

    // Moved 10 mm along Y from the menu.
    h.state_mut().workspace.select(Some(block), false);
    h.state_mut().run_command(&ctx, CommandId::MoveBody);
    settle(&mut h);
    h.state_mut().feature.as_mut().unwrap().world_axis = 1;
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    apply(&mut h);
    let min = h.state().workspace.built.mass[&block].min;
    assert!((min[1] - 10.0).abs() < 0.2, "{min:?}");
}

#[test]
fn a_moved_body_lines_up_with_the_sides_of_another() {
    use crate::handles::{Grip, snap_offsets};
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    for args in [
        json!({"size": [10, 10, 10]}),
        json!({"size": [10, 10, 10], "at": [30, 0, 0]}),
    ] {
        let c =
            shapeit_document::commands::command(h.state().workspace.document(), "model.box", &args)
                .unwrap();
        h.state_mut()
            .workspace
            .change("box", |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    let first = h.state().workspace.document().steps[0].id;
    let offsets = snap_offsets(
        &h.state().workspace,
        &Grip::Move {
            body: first,
            axis: 0,
        },
    );
    // Touching it (20), level with it (30), and the two far lines up.
    for want in [20.0, 30.0, 40.0] {
        assert!(
            offsets.iter().any(|d| (d - want).abs() < 0.2),
            "{offsets:?}"
        );
    }
    assert!(
        snap_offsets(
            &h.state().workspace,
            &Grip::PushPull {
                body: first,
                at: [0.0; 3]
            }
        )
        .is_empty()
    );
}

fn right_click(h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.step();
    h.run();
}

#[test]
fn the_toolbar_places_a_box_and_dims_what_cannot_run() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.settings.toolbar = true;
    let mut h = harness(app);
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    // The solids are behind one button of the rail, the booleans behind
    // another, where they wait for two bodies.
    h.get_by_label("Boolean operations").click();
    h.run();
    let union = h.get_by_label("Union");
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&union).is_disabled());
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_label("Shapes and construction").click();
    h.run();
    h.get_by_label("Box").click();
    h.run();
    assert!(h.state().viewport.placing.is_some());
    h.state_mut().viewport.placing = None;

    // The right-click menu over empty space offers new bodies; with an
    // edge picked, it offers rounding.
    let rect = h.state().viewport.last.as_ref().unwrap().0;
    h.get_by_role(egui::Role::Canvas).click_secondary();
    h.run();
    assert_eq!(h.get_all_by_label("Box").count(), 1);
    assert_eq!(h.get_all_by_label("Fillet").count(), 1);
    h.key_press(egui::Key::Escape);
    h.run();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [20, 20, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Edge(0))), false);
    h.run();
    // The rail, the bar by the selection and now the menu.
    right_click(&mut h, rect.left_top() + egui::vec2(30.0, 30.0));
    assert_eq!(h.get_all_by_label("Fillet").count(), 3);
    assert_eq!(h.get_all_by_label("Chamfer").count(), 3);
    h.key_press(egui::Key::Escape);
    h.run();

    // Hidden, the toolbar is not drawn, and the setting is kept.
    h.state_mut().settings.toolbar = false;
    h.run();
    assert!(h.query_by_label("Boolean operations").is_none());
}

#[test]
fn a_variable_is_added_in_the_sidebar_and_the_model_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    h.get_by_label("Variables").click();
    h.run();
    assert!(h.query_by_label("No variables yet").is_some());
    h.get_by_label("+ Add").click();
    h.run();
    h.get_by_label("Create").click();
    settle(&mut h);
    let doc = h.state().workspace.document();
    assert_eq!(doc.variables.len(), 1);
    assert_eq!(doc.variables[0].name, "p1");
    // A box sized by p1 follows it.
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": ["p1", "p1", "p1"]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    assert!((h.state().workspace.built.mass[&block].volume - 1000.0).abs() < 1e-3);
    assert!(h.query_by_label_contains("used in 1 step").is_some());
    // The value typed in the card and Enter.
    h.state_mut().variables_ui.rows[0].expression = "20".into();
    h.state_mut().variables_ui.refused = None;
    let row = h.state().variables_ui.rows[0].clone();
    let _ = h.state_mut().change_variables_for_test(&row);
    settle(&mut h);
    assert!((h.state().workspace.built.mass[&block].volume - 8000.0).abs() < 1e-3);
    // One undo takes the change back.
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert!((h.state().workspace.built.mass[&block].volume - 1000.0).abs() < 1e-3);
}

#[test]
fn the_timeline_shows_steps_and_suppresses_one_from_its_menu() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    for (name, args) in [
        ("model.box", serde_json::json!({"size": [10, 10, 10]})),
        (
            "model.sphere",
            serde_json::json!({"radius": 3, "at": [30, 0, 0]}),
        ),
    ] {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    assert_eq!(h.state().workspace.built.states.len(), 2);
    let chip = h.get_by_label("2. Sphere");
    chip.click();
    settle(&mut h);
    let sphere = h.state().workspace.document().steps[1].id;
    assert!(h.state().workspace.selection.contains(&sphere));
    h.state_mut()
        .timeline_action(crate::timeline::TimelineAction::Suppress(sphere, true));
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    let first = h.state().workspace.document().steps[0].id;
    h.state_mut()
        .timeline_action(crate::timeline::TimelineAction::RollBack(Some(first)));
    settle(&mut h);
    assert!(h.query_by_label("Roll to the end").is_some());
    h.get_by_label("Roll to the end").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().rollback, None);
    // Three undos: the roll to the end, the rollback, the suppression.
    for _ in 0..3 {
        h.state_mut().workspace.undo();
    }
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
}

#[test]
fn the_slow_window_lists_steps_by_cost() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [10, 10, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    h.get_by_label("View").click();
    h.run();
    h.get_by_label("Why is it slow…").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("The last rebuild took").is_some());
    // The timeline chip and the window's row.
    assert_eq!(h.query_all_by_label("1. Box").count(), 2);
}

#[test]
fn a_requirement_is_added_from_the_tab_and_says_whether_it_is_met() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [300, 20, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    h.get_by_label("Requirements").click();
    h.run();
    assert!(h.query_by_label("No requirements yet").is_some());
    h.get_by_label("+ Add").click();
    h.run();
    h.get_by_label("Fits the printer bed").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().requirements.len(), 1);
    // 300 mm does not fit a 220 × 220 bed.
    assert!(h.query_by_label("× not met").is_some());
    assert!(h.query_by_label("0 of 1 met").is_some());
    // A bigger bed through a variable.
    h.state_mut().workspace.change("bed", |d| {
        d.set_variable("bed", "320", None).unwrap();
        let id = d.requirements[0].id;
        d.set_requirement(
            id,
            shapeit_document::requirements::Rule::FitsBed {
                x: "bed".into(),
                y: "220".into(),
                z: "250".into(),
            },
        )
        .unwrap();
    });
    settle(&mut h);
    assert!(h.query_by_label("√ met").is_some());
}

#[test]
fn unsaved_work_is_autosaved_and_offered_after_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let autosaves = Paths::portable_in(dir.path()).data.join("autosave");
    // A run that crashed with a box not saved.
    {
        let mut d = shapeit_document::Document::new();
        let c = shapeit_document::commands::command(
            &d,
            "model.box",
            &serde_json::json!({"size": [10, 10, 10]}),
        )
        .unwrap();
        shapeit_document::commands::apply(&mut d, c);
        let saver = shapeit_document::autosave::Autosave::start(&autosaves).unwrap();
        saver.write(&d, None, "bracket").unwrap();
        saver.abandon();
    }
    let mut app = app_in(dir.path());
    app.recovery.delay = Some(std::time::Duration::ZERO);
    app.find_orphans();
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Recover unsaved work").is_some());
    // As tall as what it offers, not as the window.
    let title = h.get_by_label("Recover unsaved work").rect();
    let later = h.get_by_label("Later").rect();
    assert!(later.bottom() - title.top() < 300.0, "{title:?} {later:?}");
    h.get_by_label("Open").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    assert!(h.state().workspace.editor.is_dirty());
    assert!(h.query_by_label("Recover unsaved work").is_none());
    // This run's own copy replaced the old one.
    let copies = |dir: &std::path::Path| {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "shapeit"))
            .count()
    };
    assert_eq!(copies(&autosaves), 1);
    // Saving removes the copy.
    let file = dir.path().join("saved.shapeit");
    h.state_mut().workspace.save_to(&file).unwrap();
    settle(&mut h);
    assert_eq!(copies(&autosaves), 0);
    // A new change is copied again once due.
    h.state_mut().workspace.change("look", |d| {
        d.units = shapeit_document::Units::Cm;
    });
    settle(&mut h);
    assert_eq!(copies(&autosaves), 1);
}

#[test]
fn a_version_is_saved_and_gone_back_to_from_the_file_menu() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let add = |h: &mut egui_kittest::Harness<'_, ShapeItApp>, size: f64| {
        let c = shapeit_document::commands::command(
            h.state().workspace.document(),
            "model.box",
            &serde_json::json!({"size": [size, size, size]}),
        )
        .unwrap();
        h.state_mut()
            .workspace
            .change("box", |d| shapeit_document::commands::apply(d, c));
    };
    add(&mut h, 10.0);
    settle(&mut h);
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Versions…").click();
    h.run();
    assert!(h.query_by_label_contains("No versions yet").is_some());
    h.state_mut().versions_ui.name = "one box".into();
    h.get_by_label("Save version").click();
    settle(&mut h);
    add(&mut h, 4.0);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 2);
    h.get_by_label("Go back").click();
    settle(&mut h);
    let doc = h.state().workspace.document();
    assert_eq!(doc.steps.len(), 1);
    assert_eq!(doc.versions.len(), 2);
    assert_eq!(doc.versions[1].name, "Before going back");
    // Deleting asks a second time.
    let delete = h.query_all_by_label("Delete").next().unwrap();
    delete.click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().versions.len(), 2);
    h.get_by_label("Delete for good?").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().versions.len(), 1);
}

#[test]
fn a_variant_is_made_switched_and_compared_on_the_timeline() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    for size in [10.0, 4.0] {
        let c = shapeit_document::commands::command(
            h.state().workspace.document(),
            "model.box",
            &serde_json::json!({"size": [size, size, size]}),
        )
        .unwrap();
        h.state_mut()
            .workspace
            .change("box", |d| shapeit_document::commands::apply(d, c));
        settle(&mut h);
    }
    h.get_by_label("+ Variant").click();
    settle(&mut h);
    // A and B, B in use, with both steps.
    assert!(h.query_by_label("A").is_some());
    assert!(h.query_by_label("B").is_some());
    assert_eq!(h.state().workspace.document().variant, 2);
    assert_eq!(h.state().workspace.document().steps.len(), 2);
    // Back to A, and a variant C from the first step: the second box is
    // its own copy there, so C can drop it and A keeps it.
    h.get_by_label("A").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().variant, 1);
    let first = h.state().workspace.document().steps[0].id;
    h.state_mut().create_variant(Some(first));
    settle(&mut h);
    assert_eq!(h.state().workspace.document().variant, 3);
    h.state_mut().workspace.change("delete", |d| {
        let last = d.steps[1].id;
        d.delete_step(last)
    });
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    // Compare A with C: shown as a proposal; accepting switches to A.
    h.state_mut().compare_variant(1);
    settle(&mut h);
    assert!(h.query_by_label_contains("Variant A compared").is_some());
    h.get_by_label("Switch to it").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().variant, 1);
    assert_eq!(h.state().workspace.document().steps.len(), 2);
}

#[test]
fn comparing_a_variant_made_from_the_end_and_switching_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    h.get_by_label("+ Variant").click();
    settle(&mut h);
    add_step(&mut h, "model.sphere", serde_json::json!({"radius": 4}));
    h.state_mut().compare_variant(1);
    settle(&mut h);
    h.get_by_label("Switch to it").click();
    settle(&mut h);
    let d = h.state().workspace.document();
    assert!(h.state().notices.is_empty(), "{:?}", h.state().notices);
    assert_eq!(d.variant, 1);
    assert_eq!(d.steps.len(), 1);
}

fn add_step(h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value) {
    let c =
        shapeit_document::commands::command(h.state().workspace.document(), name, &args).unwrap();
    h.state_mut()
        .workspace
        .change("add", |d| shapeit_document::commands::apply(d, c));
    settle(h);
}

#[test]
fn a_configuration_is_imported_and_applied_from_the_variables_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    h.state_mut()
        .workspace
        .change("var", |d| d.set_variable("size", "10", None).unwrap());
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": ["size", "size", "size"]}),
    );
    h.get_by_label("Variables").click();
    h.run();
    assert!(
        h.query_by_label_contains("A configuration is a named set")
            .is_some()
    );
    // A CSV as a spreadsheet in Russian writes it.
    let csv = dir.path().join("t.csv");
    std::fs::write(&csv, "Исполнение;size\nsmall;5,5\nlarge;20\n").unwrap();
    h.state_mut().load_table(&csv);
    settle(&mut h);
    assert_eq!(h.query_all_by_label("small").count(), 2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "large")
        .click();
    settle(&mut h);
    let d = h.state().workspace.document();
    assert_eq!(d.table.as_ref().unwrap().active, Some(1));
    assert_eq!(d.variables[0].expression, "20");
    let size: f64 = h
        .state()
        .workspace
        .built
        .mass
        .values()
        .map(|m| m.volume)
        .sum();
    assert!((size - 8000.0).abs() < 1.0, "{size}");
    // Out as XLSX and back.
    let xlsx = dir.path().join("t.xlsx");
    h.state_mut().save_table(&xlsx);
    let back = shapeit_table::read_xlsx(&std::fs::read(&xlsx).unwrap()).unwrap();
    assert_eq!(back[2], ["large", "20"]);
}

#[test]
fn a_part_comes_from_the_library_and_its_card_changes_it_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Parts);
    h.run();
    assert!(h.query_by_label("Parts library").is_some());
    // The group filter leaves the fasteners.
    h.get_by_label("Fasteners").click_accesskit();
    h.run();
    assert!(h.query_by_label("Ball bearing").is_none());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Hex nut")
        .click_accesskit();
    settle(&mut h);
    let steps = h.state().workspace.document().steps.clone();
    assert_eq!(steps.len(), 1);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    assert!(h.state().workspace.built.meshes.contains_key(&steps[0].id));
    assert_eq!(h.get_all_by_label("Hex nut M8").count(), 2);
    // A bigger size replaces the same step.
    h.state_mut()
        .parts
        .card
        .as_mut()
        .unwrap()
        .fields
        .insert("size", "M12".into());
    h.state_mut().part_changed();
    settle(&mut h);
    let steps = h.state().workspace.document().steps.clone();
    assert_eq!(steps.len(), 1);
    assert!(matches!(
        &steps[0].operation,
        shapeit_document::Operation::Part { params, .. } if params["size"] == "M12"
    ));
    assert_eq!(h.get_all_by_label("Hex nut M12").count(), 2);
    h.get_by_label("Done").click_accesskit();
    h.run();
    assert!(h.state().parts.card.is_none());
}

#[test]
fn a_safety_factor_of_a_part_becomes_a_requirement() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    h.state_mut().insert_part("bolt_hex");
    settle(&mut h);
    assert!(h.query_by_label("Calculation").is_some() || h.query_by_label("CALCULATION").is_some());
    let buttons = h.get_all_by_label("Keep as a requirement").count();
    assert!(buttons >= 1, "{buttons}");
    h.get_all_by_label("Keep as a requirement")
        .next()
        .unwrap()
        .click_accesskit();
    settle(&mut h);
    let requirements = h.state().workspace.document().requirements.clone();
    assert_eq!(requirements.len(), 1);
    assert!(matches!(
        requirements[0].rule,
        shapeit_document::requirements::Rule::Calculation { .. }
    ));
    assert!(h.query_by_label("√ Requirements met").is_some());
}

#[test]
fn a_longer_part_title_does_not_move_the_fields_of_its_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    h.state_mut().tr = shapeit_i18n::Localizer::new(shapeit_i18n::Language::Russian);
    h.run();
    let tr = shapeit_i18n::Localizer::new(shapeit_i18n::Language::Russian);
    let field = tr.tr("part-size");
    let mut at = Vec::new();
    // One title fits a line, the other takes two.
    for (part, size) in [("bolt_hex", "M8"), ("bolt_socket", "M16")] {
        h.state_mut().insert_part(part);
        settle(&mut h);
        let card = h.state_mut().parts.card.as_mut().unwrap();
        card.fields.insert("size", size.to_owned());
        settle(&mut h);
        at.push(h.get_by_label(&field).rect().top());
    }
    assert!((at[0] - at[1]).abs() < 0.5, "{at:?}");
}

#[test]
fn a_frame_is_put_on_the_last_sketch_in_space_with_its_cut_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let ctx = h.ctx.clone();
    // Without a sketch in space it says what to draw first.
    let before = h.state().notices.len();
    h.state_mut().run_command(&ctx, CommandId::Frame);
    h.run();
    assert_eq!(h.state().notices.len(), before + 1);
    assert!(h.state().workspace.document().steps.is_empty());
    add_step(&mut h, "sketch.new", serde_json::json!({"plane": "space"}));
    add_step(
        &mut h,
        "sketch.polyline",
        serde_json::json!({"sketch": 1, "points": [[0,0,0],[500,0,0],[500,0,400]]}),
    );
    h.state_mut().run_command(&ctx, CommandId::Frame);
    settle(&mut h);
    let steps = h.state().workspace.document().steps.clone();
    assert_eq!(steps.len(), 2);
    assert!(h.state().workspace.built.meshes.contains_key(&steps[1].id));
    assert!(h.query_by_label("Cut list").is_some() || h.query_by_label("CUT LIST").is_some());
    // Another section replaces the same step.
    h.state_mut().parts.frame.as_mut().unwrap().section = "tube_sq_40x2".into();
    h.state_mut().frame_changed();
    settle(&mut h);
    let steps = h.state().workspace.document().steps.clone();
    assert_eq!(steps.len(), 2);
    assert!(matches!(
        &steps[1].operation,
        shapeit_document::Operation::Frame { section, .. } if section == "tube_sq_40x2"
    ));
}

#[test]
fn a_document_saved_as_a_blank_goes_in_from_my_blanks_and_its_card_sets_a_parameter() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    // Its own folder: the one the first window set may be another test's.
    shapeit_document::blanks::set_folder(Some(dir.path().join("blanks")));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let ctx = h.ctx.clone();
    // Nothing to save yet.
    let before = h.state().notices.len();
    h.state_mut().run_command(&ctx, CommandId::SaveBlank);
    assert!(h.state().blanks.save.is_none());
    assert_eq!(h.state().notices.len(), before + 1);
    h.state_mut().workspace.change("var", |d| {
        d.set_variable("w", "30", None).unwrap();
        d.set_variable("half", "w / 2", None).unwrap();
    });
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": ["w", 20, 5]}),
    );
    h.state_mut().run_command(&ctx, CommandId::SaveBlank);
    settle(&mut h);
    {
        let dialog = h.state().blanks.save.as_ref().unwrap();
        // A plain number is ticked, an expression is not.
        assert!(dialog.rows.iter().any(|r| r.variable == "w" && r.on));
        assert!(dialog.rows.iter().any(|r| r.variable == "half" && !r.on));
    }
    let name = format!("Plate {}", std::process::id());
    {
        let dialog = h.state_mut().blanks.save.as_mut().unwrap();
        dialog.name = name.clone();
        dialog.rows[0].min = "10".into();
        dialog.rows[0].max = "100".into();
    }
    h.get_by_label("Save").click_accesskit();
    settle(&mut h);
    assert!(h.state().blanks.save.is_none(), "{:?}", h.state().notices);
    let folder = shapeit_document::blanks::folder().unwrap();
    let file = folder.join(shapeit_document::blanks::file_name(&name));
    assert!(file.is_file());

    // The blank goes in from My blanks.
    h.state_mut().run_command(&ctx, CommandId::Parts);
    settle(&mut h);
    h.get_by_label("• My blanks").click_accesskit();
    settle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, &name)
        .click_accesskit();
    settle(&mut h);
    let steps = h.state().workspace.document().steps.clone();
    assert_eq!(steps.len(), 2);
    let blank = steps[1].id;
    assert!(matches!(
        &steps[1].operation,
        shapeit_document::Operation::Blank { .. }
    ));
    assert!(h.state().workspace.built.meshes.contains_key(&blank));
    assert_eq!(h.state().workspace.document().looks[&blank].name, name);
    // The card sets w; out of its range it says so and keeps the step.
    h.state_mut().blanks.card.as_mut().unwrap().fields[0].1 = "45".into();
    h.state_mut().blank_changed();
    settle(&mut h);
    let params =
        shapeit_document::blanks::params_of(&h.state().workspace.document().steps[1].operation);
    assert_eq!(params[0].1, 45.0);
    h.state_mut().blanks.card.as_mut().unwrap().fields[0].1 = "500".into();
    h.state_mut().blank_changed();
    assert!(h.state().blanks.card.as_ref().unwrap().error.is_some());
}

/// Waits for the editor's script to end.
fn finish_script(h: &mut Harness<'static, ShapeItApp>) {
    for _ in 0..400 {
        h.step();
        if !h
            .state()
            .scripts
            .editor
            .as_ref()
            .is_some_and(|e| e.running())
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle(h);
}

#[test]
fn a_script_goes_in_as_a_step_whose_card_sets_its_parameter() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Script);
    settle(&mut h);
    // A line that is not code: the error names its line.
    h.state_mut().scripts.editor.as_mut().unwrap().code = "let a = 1;\nlet b = a +;\n".into();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Check")
        .click_accesskit();
    finish_script(&mut h);
    let error = h
        .state()
        .scripts
        .editor
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap();
    assert_eq!(error.line, Some(2));
    h.get_by_label("Line 2");
    // The example shelf, as a step.
    h.state_mut().scripts.editor.as_mut().unwrap().code =
        shapeit_document::scripts::HEX_SHELF.into();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert as a step")
        .click_accesskit();
    finish_script(&mut h);
    assert!(h.state().scripts.editor.is_none());
    let step = h.state().scripts.card.as_ref().unwrap().step;
    let volume = |h: &Harness<'static, ShapeItApp>| {
        h.state().workspace.built.bodies[&step]
            .mass_properties(0.01)
            .volume
    };
    let first = volume(&h);
    assert!(first > 100_000.0, "{first}");
    assert_eq!(h.state().workspace.document().looks[&step].name, "Script");
    // The card sets the side; out of range it says so.
    {
        let card = h.state_mut().scripts.card.as_mut().unwrap();
        let side = card
            .fields
            .iter_mut()
            .find(|(p, _)| p.name == "side")
            .unwrap();
        side.1 = "200".into();
    }
    h.state_mut().script_changed();
    settle(&mut h);
    // The ring between the hexagons grows about as the side: 1.7 times.
    assert!(volume(&h) > first * 1.6);
    {
        let card = h.state_mut().scripts.card.as_mut().unwrap();
        card.fields[0].1 = "5".into();
    }
    h.state_mut().script_changed();
    assert!(h.state().scripts.card.as_ref().unwrap().error.is_some());
    // The card has grown by the error: draw it before clicking.
    h.run();
    h.get_by_label("side: from 40 … 400");
    // «Edit code» opens the step's code; updating keeps the parameter.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Edit code")
        .click();
    settle(&mut h);
    let editor = h.state().scripts.editor.as_ref().unwrap();
    assert_eq!(editor.step, Some(step));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Update the step")
        .click_accesskit();
    finish_script(&mut h);
    let shapeit_document::Operation::Script { params, .. } =
        &h.state().workspace.document().step(step).unwrap().operation
    else {
        panic!("not a script");
    };
    assert_eq!(params["side"], 200.0);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
}

#[test]
fn an_endless_script_is_stopped_and_the_window_keeps_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Script);
    settle(&mut h);
    h.state_mut().scripts.editor.as_mut().unwrap().code = "loop {}".into();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Check")
        .click_accesskit();
    h.step();
    h.step();
    assert!(h.state().scripts.editor.as_ref().unwrap().running());
    // Frames go on while it runs.
    let started = std::time::Instant::now();
    for _ in 0..5 {
        h.step();
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Stop")
        .click_accesskit();
    finish_script(&mut h);
    let error = h
        .state()
        .scripts
        .editor
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap();
    assert_eq!(error.kind, shapeit_document::scripts::ErrorKind::Stopped);
}

#[test]
fn a_saved_script_is_found_by_name_and_runs_on_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Script);
    settle(&mut h);
    {
        let editor = h.state_mut().scripts.editor.as_mut().unwrap();
        editor.name = "Three boxes".into();
        editor.code =
            "for i in 0..3 { run(\"model.box\", #{ size: [5, 5, 5], at: [i * 10, 0, 0] }); }"
                .into();
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save as a command")
        .click_accesskit();
    settle(&mut h);
    h.state_mut().scripts.editor = None;
    h.run();
    // The context menu of the view offers it too.
    assert_eq!(h.state().viewport.scripts[0].0, "Three boxes");
    // Ctrl+K finds commands of the program and the saved script.
    h.state_mut().run_command(&ctx, CommandId::FindCommand);
    settle(&mut h);
    h.state_mut().scripts.find.as_mut().unwrap().query = "sphere".into();
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Sphere");
    h.state_mut().scripts.find.as_mut().unwrap().query = "three".into();
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Three boxes")
        .click_accesskit();
    finish_script(&mut h);
    assert!(h.state().scripts.find.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 3);
    // One change: one undo takes all three away.
    h.state_mut().workspace.undo();
    assert!(h.state().workspace.document().steps.is_empty());
}

#[test]
fn a_sheet_is_made_from_a_sketch_and_its_flat_pattern_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run();
    h.get_by_label("Close").click_accesskit();
    h.run();
    let ctx = h.ctx.clone();
    // No sheet yet: the flat pattern says how to make one.
    let before = h.state().notices.len();
    h.state_mut().run_command(&ctx, CommandId::FlatPattern);
    h.run();
    assert_eq!(h.state().notices.len(), before + 1);
    add_step(&mut h, "sketch.new", serde_json::json!({"plane": "xy"}));
    add_step(
        &mut h,
        "sketch.rectangle",
        serde_json::json!({"sketch": 1, "corner": [0, 0], "opposite": [80, 50]}),
    );
    h.state_mut().run_command(&ctx, CommandId::SheetBase);
    settle(&mut h);
    assert!(h.query_by_label("Steel").is_some());
    h.get_by_label("Aluminium").click_accesskit();
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let body = h.state().workspace.document().steps.last().unwrap().id;
    assert!(matches!(
        &h.state().workspace.document().steps.last().unwrap().operation,
        shapeit_document::Operation::SheetBase { material: Some(m), .. } if m == "aluminium"
    ));
    add_step(
        &mut h,
        "sheet.flange",
        serde_json::json!({"body": format!("b{}", body.0), "at": [40, 0, 0], "length": 20}),
    );
    h.state_mut().workspace.selection = vec![body];
    h.state_mut().run_command(&ctx, CommandId::FlatPattern);
    settle(&mut h);
    assert!(h.query_by_label("Save DXF…").is_some());
    assert!(h.query_by_label("Allowance").is_some());
    h.state_mut().run_command(&ctx, CommandId::Nesting);
    settle(&mut h);
    assert!(h.state().sheet.nest.is_some());
}

/// A window with one box in it.
fn with_a_box(dir: &std::path::Path) -> Harness<'static, ShapeItApp> {
    let mut h = harness(app_in(dir));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.state_mut().place(None);
    settle(&mut h);
    h
}

#[test]
fn a_material_is_given_from_its_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(Some(body), false);
    h.state_mut().run_command(&ctx, CommandId::Material);
    h.run();
    h.get_by_label("Aluminium").click();
    h.run();
    assert_eq!(
        h.state().workspace.document().material_of(body).id,
        "aluminium"
    );
    h.get_by_label("Done").click();
    h.run();
    assert!(!h.state().show.materials);
    // The material is a change of the document like any other.
    h.state_mut().run_command(&ctx, CommandId::Undo);
    settle(&mut h);
    assert_eq!(
        h.state().workspace.document().material_of(body).id,
        "default"
    );
}

#[test]
fn the_lighting_card_sets_the_scene() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Environment);
    h.run();
    h.get_by_label("Outdoor").click();
    h.run();
    assert_eq!(h.state().workspace.document().scene.environment, "outdoor");
    let realistic = h.state().viewport.realistic;
    h.state_mut().run_command(&ctx, CommandId::ViewRealistic);
    h.run();
    assert_ne!(h.state().viewport.realistic, realistic);
}

/// Runs frames until the picture or recording being made is done.
fn finish_job(h: &mut Harness<'static, ShapeItApp>) {
    let started = std::time::Instant::now();
    while h.state().show.job.is_some() {
        assert!(started.elapsed().as_secs() < 300, "the job does not finish");
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
}

#[test]
fn the_cards_of_showing_open_and_write_their_files() {
    use crate::show_ui::{ImageCard, RecordCard, Saving, ViewerCard};

    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    for (command, title) in [
        (CommandId::SaveImage, "Picture"),
        (CommandId::Record, "Animation"),
        (CommandId::ExportViewer, "HTML viewer"),
    ] {
        h.state_mut().run_command(&ctx, command);
        h.run();
        h.get_by_label(title);
        h.get_by_label("Cancel").click();
        h.run();
    }

    let out = |name: &str| dir.path().join(name);
    let viewer = Saving::Viewer(ViewerCard { ar: true });
    h.state_mut().save_shown(&out("m.html"), viewer);
    h.step();
    for name in ["m.html", "m.usdz", "m.glb"] {
        assert!(out(name).is_file(), "{name}");
    }
    let image = Saving::Image(ImageCard {
        width: 160,
        height: 120,
        ..ImageCard::default()
    });
    h.state_mut().save_shown(&out("m.png"), image);
    finish_job(&mut h);
    let png = std::fs::read(out("m.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    let record = Saving::Record(RecordCard {
        width: 64,
        height: 48,
        fps: 4,
        seconds: 1.0,
        ..RecordCard::default()
    });
    h.state_mut().save_shown(&out("m.gif"), record);
    finish_job(&mut h);
    assert!(std::fs::read(out("m.gif")).unwrap().starts_with(b"GIF8"));
}

fn finish_make(h: &mut Harness<'static, ShapeItApp>) {
    let started = std::time::Instant::now();
    while h.state().make.job.is_some() {
        assert!(started.elapsed().as_secs() < 300, "the job does not finish");
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    settle(h);
}

fn only_body(h: &Harness<'static, ShapeItApp>) -> shapeit_document::StepId {
    *h.state().workspace.built.meshes.keys().next().unwrap()
}

#[test]
fn a_lattice_is_built_from_its_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let body = only_body(&h);
    let solid = h.state().workspace.built.mass[&body].volume;
    h.state_mut().run_command(&ctx, CommandId::Lattice);
    h.run();
    h.get_by_label("Honeycomb").click();
    h.run();
    h.get_by_label("Build").click();
    settle(&mut h);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    assert!(h.state().workspace.built.mass[&body].volume < solid * 0.8);
}

#[test]
fn a_relief_is_raised_on_the_picked_face() {
    let dir = tempfile::tempdir().unwrap();
    let picture = dir.path().join("white.png");
    image::GrayImage::from_pixel(4, 4, image::Luma([255]))
        .save(&picture)
        .unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let body = only_body(&h);
    // Without a face the command says so and opens nothing.
    h.state_mut().run_command(&ctx, CommandId::Relief);
    assert!(h.state().make.card.is_none());
    let top = h.state().workspace.built.mass[&body].max[2];
    let face = {
        let mesh = &h.state().workspace.built.meshes[&body];
        (0..mesh.faces.len())
            .find(|&k| {
                let (start, end) = mesh.faces[k];
                mesh.indices[start as usize * 3..end as usize * 3]
                    .iter()
                    .all(|&i| (f64::from(mesh.positions[i as usize][2]) - top).abs() < 1e-3)
            })
            .unwrap()
    };
    let ws = &mut h.state_mut().workspace;
    ws.select(Some(body), false);
    ws.parts
        .push((body, shapeit_document::commands::Part::Face(face)));
    h.state_mut().run_command(&ctx, CommandId::Relief);
    h.run();
    h.state_mut().set_relief_picture(&picture);
    h.run();
    h.get_by_label("Build").click();
    settle(&mut h);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    let raised = h.state().workspace.built.mass[&body].max[2];
    assert!((raised - top - 0.8).abs() < 0.01, "{top} -> {raised}");
}

#[test]
fn a_mould_of_two_halves_is_made_and_the_part_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let part = only_body(&h);
    h.state_mut().run_command(&ctx, CommandId::Mold);
    h.run();
    h.get_by_label("Build").click();
    h.step();
    finish_make(&mut h);
    assert_eq!(h.state().workspace.built.bodies.len(), 3);
    assert!(h.state().workspace.document().looks[&part].hidden);
}

#[test]
fn orientation_and_estimate_cards_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let body = only_body(&h);
    h.state_mut().run_command(&ctx, CommandId::PrintEstimate);
    h.run();
    assert!(h.query_by_label_contains(" g · ").is_some());
    h.state_mut().run_command(&ctx, CommandId::PrintOrientation);
    h.run();
    h.get_all_by_label("Lay down").next().unwrap().click();
    settle(&mut h);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    let low = h.state().workspace.built.mass[&body].min[2];
    assert!(
        low.abs() < 1e-3,
        "the part stands on the bed: {low} {:?}",
        h.state().workspace.document().steps
    );
}

#[test]
fn a_3mf_for_a_slicer_carries_extruders_and_modifiers() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let body = only_body(&h);
    h.state_mut().workspace.change("print", |d| {
        let look = d.looks.entry(body).or_default();
        look.extruder = 2;
        look.print = shapeit_document::PrintRole::Modifier;
    });
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::SlicerExport);
    h.run();
    h.get_by_label("PrusaSlicer").click();
    h.run();
    let items = h.state().slicer_items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].volumes[0].extruder, 2);
    let file = dir.path().join("part.3mf");
    h.state_mut()
        .write_slicer_file(&file, shapeit_io::slicer::Flavour::Prusa);
    assert!(std::fs::read(&file).unwrap().starts_with(b"PK"));
}

#[test]
fn a_printer_is_added_and_asked_for_its_status() {
    use std::io::{Read, Write};

    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let printer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 4096];
        let n = stream.read(&mut request).unwrap();
        let reply = r#"{"result":{"status":{"print_stats":{"state":"standby","filename":""},"virtual_sdcard":{"progress":0}}}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .unwrap();
        String::from_utf8_lossy(&request[..n]).into_owned()
    });
    h.state_mut().run_command(&ctx, CommandId::SendToPrinter);
    h.run();
    h.state_mut().make.draft.name = "Voron".into();
    h.state_mut().make.draft.address = address;
    h.state_mut().make.key = "secret-key".into();
    h.run();
    h.get_by_label("Add the printer").click();
    h.run();
    assert_eq!(h.state().settings.printers.len(), 1);
    // The key is in the keyring only.
    let saved = format!("{:?}", h.state().settings);
    assert!(!saved.contains("secret-key"));
    h.get_by_label("Refresh status").click();
    h.step();
    finish_make(&mut h);
    let request = printer.join().unwrap().to_lowercase();
    assert!(request.contains("x-api-key: secret-key"));
    h.run();
    // A second beside it, chosen at once; forgetting it leaves the first.
    h.get_by_label("Add another").click();
    h.run();
    h.state_mut().make.draft.name = "Prusa".into();
    h.state_mut().make.draft.address = "http://printer.local".into();
    h.run();
    h.get_by_label("Add the printer").click();
    h.run();
    assert_eq!(h.state().settings.printers.len(), 2);
    assert_eq!(h.state().settings.printers[1].id, "printer2");
    assert_eq!(h.state().make.chosen, 1);
    h.get_by_label("Forget the printer").click();
    h.run();
    assert_eq!(h.state().settings.printers[0].name, "Voron");
    h.get_by_label("Forget the printer").click();
    h.run();
    assert!(h.state().settings.printers.is_empty());
}

#[test]
fn the_print_button_of_the_toolbar_opens_its_menu() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.settings.toolbar = true;
    let mut h = harness(app);
    h.state_mut().start_closed = true;
    h.run();
    h.get_by_label("Printing and making").click();
    h.run();
    h.get_by_label("Print mass, cost and time").click();
    h.run();
    assert!(h.state().make.card.is_some());
}

#[test]
fn the_drawing_window_shows_fixes_exports_and_keeps_the_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    let ctx = egui::Context::default();
    app.run_command(&ctx, CommandId::Drawing);
    assert!(app.drawing.is_none(), "nothing to draw");
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Drawing);
    settle(&mut h);
    // The check offers to add the general tolerances.
    h.get_by_label("Fix").click();
    settle(&mut h);
    let spec = &h.state().drawing.as_ref().unwrap().spec;
    assert_eq!(spec.requirements.len(), 1, "{spec:?}");
    // Letter by letter, as a keyboard gives them: the finding about the
    // missing designation goes with the first one and the fields move up.
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Designation")
        .click();
    settle(&mut h);
    for letter in ["A", "B", "C"] {
        h.event(egui::Event::Text(letter.to_owned()));
        h.step();
    }
    settle(&mut h);
    let spec = &h.state().drawing.as_ref().unwrap().spec;
    assert_eq!(spec.title.designation, "ABC");
    // Out of the field, so the sheet catches up.
    h.key_press(egui::Key::Tab);
    settle(&mut h);
    h.get_by_label("Section on the front view").click();
    settle(&mut h);
    let path = dir.path().join("sheet.dxf");
    h.state_mut().export_drawing(&path);
    assert!(std::fs::read_to_string(&path).unwrap().contains("ENTITIES"));
    let path = dir.path().join("sheet.pdf");
    h.state_mut().export_drawing(&path);
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF"));
    h.get_by_label("Done").click();
    settle(&mut h);
    assert!(h.state().drawing.is_none());
    let kept = h.state().workspace.document().drawing.clone().unwrap();
    assert!(kept.section && kept.requirements.len() == 1);
}

/// A plate of 80 × 50 × 5 with two Ø10 holes, as a DXF.
const PLATE_DXF: &str = "0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n80\n21\n0\n0\nLINE\n10\n80\n20\n0\n11\n80\n21\n50\n0\nLINE\n10\n80\n20\n50\n11\n0\n21\n50\n0\nLINE\n10\n0\n20\n50\n11\n0\n21\n0\n0\nCIRCLE\n10\n15\n20\n25\n40\n5\n0\nCIRCLE\n10\n65\n20\n25\n40\n5\n0\nTEXT\n10\n40\n20\n-8\n1\n80\n0\nTEXT\n10\n-8\n20\n25\n1\n50\n0\nTEXT\n10\n70\n20\n40\n1\n2x%%c10\n0\nTEXT\n10\n40\n20\n-20\n1\ns5\n0\nENDSEC\n0\nEOF\n";

#[test]
fn a_drawing_is_checked_and_made_into_a_part() {
    let dir = tempfile::tempdir().unwrap();
    let drawing = dir.path().join("plate.dxf");
    std::fs::write(&drawing, PLATE_DXF).unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().open_from_drawing(&drawing);
    settle(&mut h);
    assert!(
        h.state().workspace.built.meshes.is_empty(),
        "not yet written"
    );
    h.get_by_label("Read");
    h.get_by_label("Create the part").click();
    settle(&mut h);
    assert!(h.state().from_drawing.is_none());
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    // A file that is not a drawing only leaves a message.
    let other = dir.path().join("x.pdf");
    std::fs::write(&other, b"%PDF-1.4").unwrap();
    h.state_mut().open_from_drawing(&other);
    assert!(h.state().from_drawing.is_none());
}

#[test]
fn two_picked_faces_are_mated_and_the_bill_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    for args in [
        serde_json::json!({"size": [40, 40, 10]}),
        serde_json::json!({"size": [10, 10, 10], "at": [70, 0, 0]}),
    ] {
        let app = h.state_mut();
        let made =
            shapeit_document::commands::command(app.workspace.document(), "model.box", &args)
                .unwrap();
        app.workspace.change("box", |d| {
            d.push(made.operation);
        });
    }
    settle(&mut h);
    h.state_mut().assembly.open = true;
    settle(&mut h);
    h.get_by_label("Bill of materials");
    h.get_by_label("1. Body 1: 1 pcs, 16.0 g");
    // The lower face of the small box onto the top of the big one.
    let app = h.state_mut();
    let ids: Vec<_> = app.workspace.built.bodies.keys().copied().collect();
    let face = |app: &ShapeItApp, id, z: f32, normal_z: f32| {
        let mesh = &app.workspace.built.meshes[&id];
        (0..mesh.faces.len())
            .find(|k| {
                let info = mesh.face_info(*k);
                (info.centre[2] as f32 - z).abs() < 1e-3 && info.normal[2] as f32 * normal_z > 0.9
            })
            .unwrap()
    };
    let moving = face(app, ids[1], 0.0, -1.0);
    let fixed = face(app, ids[0], 10.0, 1.0);
    app.workspace.parts = vec![
        (ids[1], shapeit_document::commands::Part::Face(moving)),
        (ids[0], shapeit_document::commands::Part::Face(fixed)),
    ];
    settle(&mut h);
    h.get_by_label("Join the faces").click();
    settle(&mut h);
    let small = &h.state().workspace.built.bodies[&ids[1]];
    assert!((small.bounding_box().0[2] - 10.0).abs() < 0.2);
    let steps = h.state().workspace.document().steps.len();
    assert_eq!(steps, 3, "one mate step");
    for name in ["bill.csv", "bill.xlsx", "steps.pdf"] {
        let path = dir.path().join(name);
        h.state_mut().export_assembly(&path);
        assert!(std::fs::metadata(&path).unwrap().len() > 20, "{name}");
    }
    assert_eq!(
        crate::assembly_ui::read_points("0 0 0; 1,5 0 0").unwrap()[1][0],
        1.5
    );
    assert!(crate::assembly_ui::read_points("0 0; 1 1 1").is_none());
}

#[test]
fn a_house_is_built_from_the_card() {
    let dir = tempfile::tempdir().unwrap();
    // Tall enough for the whole card without scrolling.
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .build_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app_in(dir.path()));
    h.ctx
        .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Building);
    settle(&mut h);
    h.get_by_label("Build").click();
    settle(&mut h);
    h.get_by_label("Window").click();
    settle(&mut h);
    h.get_by_label("Build").click();
    settle(&mut h);
    let steps = h.state().workspace.document().steps.len();
    assert_eq!(steps, 2, "{:?}", h.state().notices);

    // An opening that does not fit leaves no step.
    h.state_mut().building.offset = 3500.0;
    h.get_by_label("Build").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), steps);

    let ifc = dir.path().join("house.ifc");
    h.state_mut().export_ifc(&ifc);
    let text = std::fs::read_to_string(&ifc).unwrap();
    assert!(text.contains("IFCWALL(") && text.contains("IFCWINDOW("));
    // The notice of the export moves the card down.
    settle(&mut h);

    h.get_by_label("Plan on a drawing").click();
    settle(&mut h);
    let spec = h.state().workspace.document().drawing.clone().unwrap();
    assert_eq!(spec.plan_at, Some(1200.0));
}

#[test]
fn a_part_is_machined_from_the_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 1200.0))
        .build_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app_in(dir.path()));
    h.ctx
        .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
    settle(&mut h);
    h.state_mut()
        .checked_step("model.box", &serde_json::json!({"size": [30, 20, 6]}), "x")
        .unwrap();
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Machining);
    settle(&mut h);
    h.get_by_label("Compute").click();
    let wait = |h: &mut Harness<'static, ShapeItApp>| {
        for _ in 0..1500 {
            h.step();
            if !h.state().machining.busy() && h.state().machining.machined().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        settle(h);
    };
    wait(&mut h);
    let machined = h.state().machining.machined().unwrap();
    assert!(!machined.paths.is_empty());
    assert!(h.state().workspace.document().machining.is_some());

    let program = dir.path().join("part.nc");
    h.state_mut().save_gcode(&program);
    shapeit_cam::check_gcode(&std::fs::read_to_string(&program).unwrap()).unwrap();
    let card = dir.path().join("card.pdf");
    h.state_mut().save_route_card(&card);
    assert!(std::fs::read(&card).unwrap().starts_with(b"%PDF"));

    // Another choice makes the result stale until it is computed again.
    settle(&mut h);
    h.get_by_label("Engrave the sketches").click();
    settle(&mut h);
    h.get_by_label("The settings or the model changed: compute again.");
}

#[test]
fn a_smooth_body_is_shaped_from_the_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 1200.0))
        .build_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app_in(dir.path()));
    h.ctx
        .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Smooth);
    settle(&mut h);
    h.get_by_label("From a box").click();
    settle(&mut h);
    h.get_by_label(
        "Pick a face of a smooth body to edit its cage. Drag the points and edges of the cage.",
    );
    let body = h.state().workspace.document().steps[0].id;
    // The second face of the box cage is its top.
    let top = shapeit_document::commands::Part::Face(1);
    h.state_mut().workspace.pick_part(Some((body, top)), false);
    settle(&mut h);
    h.get_by_label("Extrude the face").click();
    settle(&mut h);
    let cage = |h: &Harness<'_, ShapeItApp>| {
        shapeit_document::subd::cage_of(h.state().workspace.document(), body)
            .unwrap()
            .clone()
    };
    assert_eq!(cage(&h).faces.len(), 10);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    h.state_mut().workspace.pick_part(Some((body, top)), false);
    settle(&mut h);
    h.get_by_label("Sharp edges").click();
    settle(&mut h);
    assert_eq!(cage(&h).creases.len(), 4);

    // A point of the cage is dragged with the mouse, in one step of undo.
    h.state_mut().workspace.pick_part(None, false);
    h.state_mut().workspace.selection = vec![body];
    settle(&mut h);
    let before = cage(&h);
    let from = h.get_by_label("Cage point 5").rect().center();
    let to = from + egui::vec2(0.0, -60.0);
    h.drag_at(from);
    h.step();
    h.hover_at(from + egui::vec2(0.0, -30.0));
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    settle(&mut h);
    let after = cage(&h);
    let changed: Vec<usize> = (0..before.points.len())
        .filter(|i| before.points[*i] != after.points[*i])
        .collect();
    assert_eq!(changed, vec![4], "only the dragged point moves");
    assert!(
        after.points[4][2] > before.points[4][2],
        "up on screen is up"
    );
    h.get_by_label("Move the point");
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(cage(&h), before);

    // An edge is picked with a click and smoothed from the card.
    let (a, b) = *before.creases.iter().next().unwrap();
    let name = format!("Cage edge {}–{}", a + 1, b + 1);
    h.get_by_label(&name).click();
    settle(&mut h);
    h.get_by_label("Smooth the edge").click();
    settle(&mut h);
    assert_eq!(cage(&h).creases.len(), 3);
}

#[test]
fn a_bar_is_checked_and_lightened_from_the_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 1400.0))
        .build_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app_in(dir.path()));
    h.ctx
        .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
    settle(&mut h);
    h.state_mut()
        .checked_step("model.box", &serde_json::json!({"size": [30, 5, 15]}), "x")
        .unwrap();
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Strength);
    settle(&mut h);
    // The faces at the two ends of x.
    let body = h.state().workspace.document().steps[0].id;
    let end = |h: &Harness<'_, ShapeItApp>, x: f64| {
        let solid = &h.state().workspace.built.bodies[&body];
        (0..6)
            .find(|f| {
                let r = shapeit_document::strength::face_region(solid, *f).unwrap();
                (r.min[0] - x).abs() < 1e-6 && (r.max[0] - x).abs() < 1e-6
            })
            .map(shapeit_document::commands::Part::Face)
            .unwrap()
    };
    let near = end(&h, 0.0);
    let far = end(&h, 30.0);
    h.state_mut().workspace.pick_part(Some((body, near)), false);
    settle(&mut h);
    h.get_by_label("Hold").click();
    settle(&mut h);
    h.state_mut().workspace.pick_part(Some((body, far)), false);
    settle(&mut h);
    h.get_by_label("Load with this force").click();
    settle(&mut h);
    h.get_by_label("Held: 1 · loaded: 1 · kept: 0");

    let wait = |h: &mut Harness<'static, ShapeItApp>| {
        for _ in 0..3000 {
            h.step();
            if !h.state().strength.busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        settle(h);
    };
    h.get_by_label("Check strength").click();
    h.step();
    wait(&mut h);
    assert!(h.state().workspace.document().study.is_some());
    // The answer is painted on the body, finely enough to show where.
    let heat = h.state().workspace.heat.clone().unwrap();
    assert_eq!(heat.body, body);
    assert!(heat.field.at([1.0, 2.5, 14.0]).unwrap() > heat.field.at([29.0, 2.5, 7.5]).unwrap());
    let palette = h.state().palette(&h.ctx);
    let meshes = crate::viewport::ViewportPanel::meshes(&h.state().workspace, &palette, false).0;
    let colours: std::collections::HashSet<[u32; 4]> = meshes[0]
        .vertices
        .iter()
        .map(|v| v.colour.map(f32::to_bits))
        .collect();
    assert!(meshes[0].vertices.len() > 100 && colours.len() > 5);
    h.get_by_label("Paint the stress on the part").click();
    settle(&mut h);
    assert!(h.state().workspace.heat.is_none());
    h.get_by_label("Optimise the shape").click();
    h.step();
    wait(&mut h);
    let deck = dir.path().join("study.inp");
    h.state_mut().save_deck(&deck);
    assert!(std::fs::read_to_string(&deck).unwrap().contains("*ELEMENT"));
    settle(&mut h);
    h.state_mut().add_optimised();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 2);
    assert_eq!(h.state().workspace.built.bodies.len(), 2);
}

#[test]
fn the_assembly_card_offers_a_screw_for_a_picked_hole() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    for (name, args) in [
        ("model.box", serde_json::json!({"size": [40, 40, 10]})),
        (
            "model.hole",
            serde_json::json!({"body": "b1", "at": [20, 20, 10], "diameter": 6.6}),
        ),
    ] {
        let command =
            shapeit_document::commands::command(h.state().workspace.document(), name, &args)
                .unwrap();
        h.state_mut().workspace.change("x", |d| {
            d.push(command.operation);
        });
        settle(&mut h);
    }
    // The wall of the hole is the face whose size is that of a cylinder.
    let body = *h.state().workspace.built.bodies.keys().next().unwrap();
    let shape = &h.state().workspace.built.bodies[&body];
    let wall = (0..shape.mesh(0.02).faces.len())
        .find(|&f| {
            matches!(
                shape
                    .measure(shapeit_core::measure::Element::Face(f))
                    .map(|m| m.measure),
                Ok(shapeit_core::measure::Measure::Face {
                    shape: shapeit_core::measure::FaceShape::Cylinder { .. },
                    ..
                })
            )
        })
        .unwrap();
    h.state_mut().workspace.pick_part(
        Some((body, shapeit_document::commands::Part::Face(wall))),
        false,
    );
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Assembly);
    settle(&mut h);
    h.get_by_label("Socket head screw").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.built.bodies.len(), 2);
    assert_eq!(h.state().workspace.document().steps.len(), 4);
}

/// The parts that run into one another are listed; a click on a pair
/// selects it, and a change of the model is said to need a new check.
#[test]
fn parts_that_overlap_are_found_and_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let block = |h: &mut Harness<'static, ShapeItApp>, x: f64| {
        h.state_mut().workspace.change("Box", |d| {
            d.push(shapeit_document::Operation::Primitive {
                primitive: shapeit_core::Primitive::Box { size: [10.0; 3] },
                at: [x, 0.0, 0.0],
            })
        });
        settle(h);
    };
    let wait = |h: &mut Harness<'static, ShapeItApp>, label: &str| {
        for _ in 0..200 {
            h.run_steps(2);
            if h.query_by_label_contains(label).is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("no {label}");
    };
    block(&mut h, 0.0);
    block(&mut h, 10.0);
    h.state_mut().run_command(&ctx, CommandId::Clashes);
    wait(&mut h, "No overlaps");
    // Two millimetres into the second.
    block(&mut h, 18.0);
    h.run_steps(2);
    assert!(h.query_by_label_contains("has changed").is_some());
    h.get_by_label("Check again").click();
    wait(&mut h, "Overlapping pairs: 1");
    h.get_by_label_contains("200.0 mm³").click();
    h.run_steps(3);
    assert_eq!(h.state().workspace.selection.len(), 2);
    // The two are shown alone and seen through, until the card closes.
    assert!((h.state().workspace.isolation.as_ref()).is_some_and(|i| i.glass && i.keep.len() == 2));
    // Hiding one part changes no shape: the list holds.
    let first = *h.state().workspace.built.bodies.keys().next().unwrap();
    h.state_mut().workspace.change("Hide", |d| {
        d.looks.entry(first).or_default().hidden = true;
    });
    settle(&mut h);
    h.run_steps(2);
    assert!(h.query_by_label_contains("has changed").is_none());
    // The other cards take its place.
    h.state_mut().run_command(&ctx, CommandId::Assembly);
    h.run_steps(3);
    assert!(h.query_by_label("Parts that overlap").is_none());
    assert!(h.state().workspace.isolation.is_none());
}

#[test]
fn ears_go_under_the_four_corners() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let command = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [40, 20, 10]}),
    )
    .unwrap();
    h.state_mut().workspace.change("x", |d| {
        d.push(command.operation);
    });
    settle(&mut h);
    h.state_mut().add_ears();
    settle(&mut h);
    let built = &h.state().workspace.built;
    assert_eq!(built.bodies.len(), 5);
    assert!(built.errors.is_empty());
}

/// Every sign the window writes is in its fonts: a missing one shows as an
/// empty box.
#[test]
fn the_fonts_have_every_sign_of_the_interface() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state().apply_theme(&ctx);
    settle(&mut h);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(root.join("src"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .filter(|p| !p.ends_with("tests.rs") && !p.ends_with("media.rs"))
        .collect();
    files.push(root.join("../shapeit-i18n/locales/ru.ftl"));
    files.push(root.join("../shapeit-i18n/locales/en.ftl"));
    let mut signs = std::collections::BTreeSet::new();
    for file in files {
        for line in std::fs::read_to_string(file).unwrap().lines() {
            if !line.trim_start().starts_with("//") && !line.starts_with('#') {
                signs.extend(line.chars().filter(|c| !c.is_ascii()));
            }
        }
    }
    let missing: String = h.ctx.fonts_mut(|fonts| {
        let font = eframe::egui::FontId::proportional(14.0);
        signs
            .into_iter()
            .filter(|c| !fonts.has_glyph(&font, *c))
            .collect()
    });
    assert!(missing.is_empty(), "no glyph for: {missing}");
}

#[test]
fn a_hole_is_picked_whole_and_carried_by_its_rim() {
    use crate::handles::Grip;
    use crate::viewport::HandleEvent;
    use serde_json::json;
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Close").click();
    settle(&mut h);
    for (name, args) in [
        ("model.box", json!({"size": [20, 20, 20]})),
        (
            "model.cylinder",
            json!({"radius": 4, "height": 40, "at": [10, 10, -10]}),
        ),
    ] {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    let steps = &h.state().workspace.document().steps;
    let (cube, pin) = (steps[0].id, steps[1].id);
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.subtract",
        &json!({"target": format!("b{}", cube.0), "tools": [format!("b{}", pin.0)]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("cut", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let mesh = h.state().workspace.built.meshes[&cube].clone();
    // Seven faces: six sides of the cube and one wall, not its pieces.
    assert_eq!(mesh.face_roots().count(), 7);
    let rim = mesh
        .edge_roots()
        .find(|&k| mesh.edge_closed(k) && mesh.edge_line(k)[0][2] > 19.0)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((cube, Part::Edge(rim))), false);
    {
        let w = &h.state().workspace;
        eprintln!(
            "RIM {rim} members {:?} rim {:?}",
            mesh.edge_members(rim),
            w.measure(cube, Part::Edge(rim)).map(|m| m.measure)
        );
        for k in mesh.face_roots() {
            eprintln!(
                "FACE {k} flat {} {:?}",
                mesh.face_info(k).flat,
                w.measure(cube, Part::Face(k)).map(|m| m.measure)
            );
        }
    }
    let handles = crate::handles::of_selection(&h.state().workspace);
    let diameter = handles
        .iter()
        .filter(|x| matches!(x.grip, Grip::Radius { .. }))
        .count();
    let carry: Vec<_> = handles
        .iter()
        .filter(|x| matches!(x.grip, Grip::MoveHole { .. }))
        .cloned()
        .collect();
    assert_eq!((diameter, carry.len()), (1, 2), "{handles:?}");
    assert!(
        (carry[0].origin.z - 20.0).abs() < 0.1,
        "{:?}",
        carry[0].origin
    );

    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&cube].volume;
    let before = volume(&h);
    h.state_mut()
        .handle_event(HandleEvent::Start(carry[0].grip.clone()));
    h.state_mut().handle_event(HandleEvent::Drag(3.0));
    settle(&mut h);
    h.state_mut().handle_event(HandleEvent::End);
    settle(&mut h);
    h.step();
    settle(&mut h);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    assert!((volume(&h) - before).abs() < 8.0, "{} {before}", volume(&h));
    let mesh = &h.state().workspace.built.meshes[&cube];
    let rim = mesh
        .edge_roots()
        .find(|&k| mesh.edge_closed(k) && mesh.edge_line(k)[0][2] > 19.0)
        .unwrap();
    let line = mesh.edge_line(rim);
    let centre_x = line
        .iter()
        .map(|p| p[0])
        .fold((f32::MAX, f32::MIN), |m, v| (m.0.min(v), m.1.max(v)));
    assert!(
        ((centre_x.0 + centre_x.1) / 2.0 - 13.0).abs() < 0.2,
        "{centre_x:?}"
    );
    assert_eq!(mesh.face_roots().count(), 7);
}

#[test]
fn shapes_are_dragged_out_and_clicked_with_the_mouse() {
    use crate::sketch_mode::Tool;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run();
    let centre = h.state().viewport.last.as_ref().unwrap().0.center();
    let button = |h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2, pressed: bool| {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    };
    let move_to = |h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2| {
        h.event(egui::Event::PointerMoved(at));
        h.step();
    };
    let curves = |h: &Harness<'static, ShapeItApp>| match &h.state().workspace.document().steps[0]
        .operation
    {
        shapeit_document::Operation::Sketch { sketch } => sketch.curves.len(),
        _ => 0,
    };

    // A letter takes the tool.
    h.key_press(egui::Key::R);
    h.step();
    assert_eq!(h.state().sketch.as_ref().unwrap().tool, Tool::Rectangle);

    // One drag, from press to release, makes the rectangle.
    let (a, b) = (
        centre + egui::vec2(30.0, 30.0),
        centre + egui::vec2(130.0, 100.0),
    );
    move_to(&mut h, a);
    button(&mut h, a, true);
    move_to(&mut h, a + egui::vec2(20.0, 20.0));
    move_to(&mut h, b);
    button(&mut h, b, false);
    settle(&mut h);
    assert_eq!(curves(&h), 4);

    // Two clicks make a circle; the first already shows as a point.
    h.key_press(egui::Key::C);
    h.step();
    let c = centre + egui::vec2(-150.0, -60.0);
    move_to(&mut h, c);
    button(&mut h, c, true);
    button(&mut h, c, false);
    let size = {
        let mode = h.state().sketch.as_ref().unwrap();
        let sketch = match &h.state().workspace.document().steps[0].operation {
            shapeit_document::Operation::Sketch { sketch } => sketch,
            _ => unreachable!(),
        };
        mode.live_size(sketch, [1000.0, 1000.0], &h.state().tr)
    };
    assert!(size.is_some_and(|s| s.starts_with("R ")), "no first point");
    let d = c + egui::vec2(40.0, 0.0);
    move_to(&mut h, d);
    button(&mut h, d, true);
    button(&mut h, d, false);
    settle(&mut h);
    assert_eq!(curves(&h), 5);

    // The new circle shows its diameter; a click opens it for typing.
    h.get_by_label_contains("Click to set the size: \u{d8}")
        .click();
    settle(&mut h);
    assert!(h.state().sketch.as_ref().unwrap().editing.is_some());
}

#[test]
fn a_hidden_body_is_not_cut_unasked() {
    use crate::sketch_mode::SketchAction;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [30, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.change("hide", |d| {
        d.looks.entry(block).or_default().hidden = true;
    });
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.state_mut().sketch_action(SketchAction::Run(
        "sketch.circle",
        serde_json::json!({"sketch": "s2", "center": [15, 15], "radius": 5}),
    ));
    settle(&mut h);
    h.get_by_label("Extrude").click();
    settle(&mut h);
    assert_eq!(h.state().feature.as_ref().unwrap().cuts, None);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
}

#[test]
fn a_body_is_renamed_in_the_properties_panel() {
    use egui::accesskit::Role;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [30, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = vec![block];
    settle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    settle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text(" lid");
    // The typed letters stay while the frames go by.
    settle(&mut h);
    h.state_mut().workspace.selection.clear();
    settle(&mut h);
    let name = h.state().object_name(block);
    assert!(name.contains("lid"), "{name}");
}

#[test]
fn a_name_is_kept_when_a_card_takes_the_panel_away() {
    use egui::accesskit::Role;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [30, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = vec![block];
    settle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    settle(&mut h);
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text(" lid");
    settle(&mut h);
    // The card takes the panel's place while the field is still being typed in.
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, shapeit_commands::CommandId::MoveBody);
    settle(&mut h);
    let name = h.state().object_name(block);
    assert!(name.contains("lid"), "{name}");
}

#[test]
fn a_join_from_the_ground_plane_takes_the_body_it_touches() {
    use crate::sketch_mode::SketchAction;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [30, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    // A rod further along the way takes more of the volume than the box.
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.cylinder",
        &serde_json::json!({"radius": 3, "height": 4, "at": [15, 15, -7]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("rod", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.state_mut().sketch_action(SketchAction::Run(
        "sketch.circle",
        serde_json::json!({"sketch": "s3", "center": [15, 15], "radius": 5}),
    ));
    settle(&mut h);
    h.get_by_label("Extrude").click();
    settle(&mut h);
    // Downwards from under the box: the two only touch.
    let card = h.state_mut().feature.as_mut().unwrap();
    card.distance = "-8".into();
    card.combine = shapeit_document::features::Combine::Join;
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    assert_eq!(h.state().feature.as_ref().unwrap().error, None);
    // The box took it, and the card says so.
    let field = |h: &Harness<'static, ShapeItApp>| {
        let combo = h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Body");
        combo.rect().center()
    };
    assert_eq!(h.state().feature.as_ref().unwrap().with, Some(block));
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
    let volume = h.state().workspace.built.mass[&block].volume;
    let want = 9000.0 + std::f64::consts::PI * 25.0 * 8.0;
    assert!((volume - want).abs() < 5.0, "{volume}");

    // Escape closes the open list, not the card with it.
    let at = field(&h);
    click_at(&mut h, at);
    settle(&mut h);
    assert!(egui::Popup::is_any_open(&h.ctx));
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    assert!(h.state().feature.is_some(), "the card went with the list");

    // Any other body it meets can be picked instead, and stays picked.
    let other = {
        let card = h.state().feature.as_ref().unwrap();
        let others: Vec<_> = card.with_any.iter().filter(|b| b.0 != block).collect();
        assert_eq!(others.len(), 1, "{others:?}");
        others[0].clone()
    };
    let at = field(&h);
    click_at(&mut h, at);
    settle(&mut h);
    h.get_all_by_label(&other.1).last().unwrap().click();
    settle(&mut h);
    for distance in ["-8", "-9"] {
        h.state_mut().feature.as_mut().unwrap().distance = distance.into();
        h.state_mut()
            .feature_action(crate::feature_card::CardAction::Changed);
        settle(&mut h);
        let card = h.state().feature.as_ref().unwrap();
        assert_eq!((card.with, &card.error), (Some(other.0), &None));
        let volume = h.state().workspace.built.mass[&block].volume;
        assert!((volume - 9000.0).abs() < 1.0, "{volume}");
    }
}

#[test]
fn a_circle_pulled_through_a_box_by_the_arrow_makes_a_hole() {
    use crate::handles::Grip;
    use crate::sketch_mode::SketchAction;
    use crate::viewport::HandleEvent;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [30, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    // Drawn on the ground plane, not on a face of the box.
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.state_mut().sketch_action(SketchAction::Run(
        "sketch.circle",
        serde_json::json!({"sketch": "s2", "center": [15, 15], "radius": 5}),
    ));
    settle(&mut h);
    h.get_by_label("Extrude").click();
    settle(&mut h);
    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&block].volume;
    let hole = |d: f64| 30.0 * 30.0 * 10.0 - std::f64::consts::PI * 25.0 * d;
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    assert_eq!(h.state().feature.as_ref().unwrap().cuts, Some(block));
    h.get_by_label("Auto: a body is in the way, cutting it");

    // The arrow pulls it on, through the whole box.
    let arrow = h.state().viewport.card_handles.first().cloned().unwrap();
    let Grip::Depth { start } = arrow.grip else {
        panic!("{arrow:?}");
    };
    h.state_mut().handle_event(HandleEvent::Start(arrow.grip));
    h.state_mut().handle_event(HandleEvent::Drag(16.0 - start));
    settle(&mut h);
    h.state_mut().handle_event(HandleEvent::End);
    settle(&mut h);
    assert!(
        h.state().feature.is_some(),
        "the card waits to be confirmed"
    );
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    assert!((volume(&h) - hole(10.0)).abs() < 5.0, "{}", volume(&h));
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );

    // Away from the box there is nothing to cut: a new body.
    h.state_mut().feature.as_mut().unwrap().distance = "-8".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    assert_eq!(h.state().feature.as_ref().unwrap().cuts, None);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
    assert!((volume(&h) - 9000.0).abs() < 1.0, "{}", volume(&h));
}

#[test]
fn edges_of_a_body_are_projected_and_tab_parts_two_typed_numbers() {
    use crate::sketch_places::{Projected, edges};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.cylinder",
        &serde_json::json!({"radius": 6, "height": 10, "at": [40, 0, 0]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("cylinder", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let plane = shapeit_sketch::SketchPlane::xy();
    // Both rims fall on the same circle of the ground plane.
    let found = edges(&h.state().workspace, &plane);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        matches!(found[0], Projected::Circle { centre, radius }
            if (centre[0] - 40.0).abs() < 0.1 && (radius - 6.0).abs() < 0.1),
        "{found:?}"
    );
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.key_press(egui::Key::R);
    h.step();
    for text in ["30", "", "10"] {
        if text.is_empty() {
            h.key_press(egui::Key::Tab);
        } else {
            h.event(egui::Event::Text(text.to_owned()));
        }
        h.step();
    }
    assert_eq!(h.state().sketch.as_ref().unwrap().typed, "30;10");
    // Tab did not walk to a button for Enter to press.
    let focus = h.ctx.memory(|m| m.focused());
    assert_eq!(focus, Some(egui::Id::unique("sketch-typing")));
}

#[test]
fn a_tool_starts_from_the_value_it_was_last_confirmed_with() {
    use crate::feature_card::CardAction;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let shell = |h: &mut Harness<'static, ShapeItApp>| {
        let c = shapeit_document::commands::command(
            h.state().workspace.document(),
            "model.box",
            &serde_json::json!({"size": [20, 20, 10]}),
        )
        .unwrap();
        h.state_mut()
            .workspace
            .change("box", |d| shapeit_document::commands::apply(d, c));
        settle(h);
        let body = h.state().workspace.document().steps.last().unwrap().id;
        h.state_mut().workspace.selection = vec![body];
        let ctx = h.ctx.clone();
        h.state_mut().run_command(&ctx, CommandId::Shell);
        settle(h);
    };
    let _ = &ctx;
    shell(&mut h);
    assert_eq!(h.state().feature.as_ref().unwrap().distance, "2");
    h.state_mut().feature.as_mut().unwrap().distance = "3".into();
    h.state_mut().feature_action(CardAction::Changed);
    settle(&mut h);
    h.state_mut().feature_action(CardAction::Apply);
    settle(&mut h);
    shell(&mut h);
    assert_eq!(h.state().feature.as_ref().unwrap().distance, "3");
}

#[test]
fn panels_are_moved_folded_and_put_back() {
    use crate::layout::{PanelId, Side};
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.settings.toolbar = true;
    let mut h = harness(app);
    h.state_mut().start_closed = true;
    h.run();
    assert_eq!(h.state().panel_place(PanelId::Objects), (Side::Left, false));

    // Folded by its button, unfolded by the strip left behind.
    h.get_by_label("Fold the Objects panel").click();
    h.run();
    assert_eq!(h.state().panel_place(PanelId::Objects), (Side::Left, true));
    h.get_by_label("Unfold the Objects panel").click();
    h.run();
    assert!(!h.state().panel_place(PanelId::Objects).1);

    // Taken by the title to the other side.
    let from = h.get_by_label("Move the Tools panel").rect().center();
    let to = egui::pos2(600.0, 25.0);
    let button = |h: &mut Harness<'static, ShapeItApp>, at, pressed| {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    };
    h.event(egui::Event::PointerMoved(from));
    h.step();
    button(&mut h, from, true);
    for t in [0.3, 0.7, 1.0] {
        h.event(egui::Event::PointerMoved(from.lerp(to, t)));
        h.step();
    }
    button(&mut h, to, false);
    h.run();
    assert_eq!(h.state().panel_place(PanelId::Tools).0, Side::Top);

    // The history does not stand on end.
    h.state_mut().put_panel(PanelId::History, Side::Left, false);
    assert_eq!(h.state().panel_place(PanelId::History).0, Side::Bottom);

    // Kept in the settings file, and put back by one command.
    let file = Paths::portable_in(dir.path()).settings_file();
    let (saved, _) = shapeit_settings::load(&file);
    assert_eq!(saved.layout["tools"].side, "top");
    h.state_mut().reset_layout();
    h.run();
    assert_eq!(h.state().panel_place(PanelId::Tools), (Side::Left, false));
}

#[test]
fn the_selection_shows_its_values_and_what_can_be_done_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [20, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    // The panel is there before anything is chosen, and says what it is for.
    h.get_by_label("Move the Properties panel");
    h.get_by_label("Choose a body or a face to see its properties.");
    let body = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = vec![body];
    h.run();
    h.get_by_label("Move the Properties panel");
    h.get_by_label("Name");
    // From the bar by the selection.
    h.get_by_label("Delete").click();
    settle(&mut h);
    assert!(h.state().workspace.built.meshes.is_empty());
}

fn click_at(h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

#[test]
fn ctrl_let_go_right_after_the_click_still_adds_to_the_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    for at in [[0, 0, 0], [40, 0, 0]] {
        add_step(
            &mut h,
            "model.box",
            serde_json::json!({"size": [10, 10, 10], "at": at}),
        );
    }
    let first = h.get_by_label("Body 1").rect().center();
    click_at(&mut h, first);
    let second = h.get_by_label("Body 2").rect().center();
    h.event(egui::Event::PointerMoved(second));
    settle(&mut h);
    // Both events in one frame, and no key held any more at its end.
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: second,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::COMMAND,
        });
    }
    settle(&mut h);
    assert_eq!(h.state().workspace.selection.len(), 2);
}

#[test]
fn objects_are_renamed_grouped_frozen_pinned_and_deleted_from_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    for at in [[0, 0, 0], [40, 0, 0]] {
        add_step(
            &mut h,
            "model.box",
            serde_json::json!({"size": [10, 10, 10], "at": at}),
        );
    }
    let ids: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    let row = |h: &Harness<'static, ShapeItApp>, name: &str| h.get_by_label(name).rect().center();
    let ctx = h.ctx.clone();

    // Renamed with F2; the file takes the new name.
    let at = row(&h, "Body 1");
    click_at(&mut h, at);
    h.key_press(egui::Key::F2);
    settle(&mut h);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    settle(&mut h);
    h.event(egui::Event::Text("Piston".to_owned()));
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().object_name(ids[0]), "Piston");

    // Frozen: not deleted.
    h.state_mut().workspace.selection.clear();
    settle(&mut h);
    let at = row(&h, "Piston");
    right_click(&mut h, at);
    h.get_by_label("Freeze").click();
    settle(&mut h);
    assert!(h.state().is_frozen(ids[0]));
    h.state_mut().workspace.selection = vec![ids[0]];
    h.state_mut().run_command(&ctx, CommandId::Delete);
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
    assert_eq!(h.state().notices.len(), 1);
    h.state_mut().notices.clear();
    h.state_mut().workspace.selection.clear();
    settle(&mut h);
    let at = row(&h, "Piston");
    right_click(&mut h, at);
    h.get_by_label("Unfreeze").click();
    settle(&mut h);

    // Fixed in place: Move refuses.
    let at = row(&h, "Piston");
    right_click(&mut h, at);
    h.get_by_label("Fix in place").click();
    settle(&mut h);
    h.state_mut().workspace.selection = vec![ids[0]];
    h.state_mut().run_command(&ctx, CommandId::MoveBody);
    settle(&mut h);
    assert!(h.state().feature.is_none());
    assert_eq!(h.state().notices.len(), 1);
    h.state_mut().notices.clear();

    // Grouped, both eyes shut at once.
    h.state_mut().workspace.selection = ids.clone();
    settle(&mut h);
    let at = row(&h, "Body 2");
    right_click(&mut h, at);
    h.get_by_label("Group together").click();
    settle(&mut h);
    let at = row(&h, "Group 1");
    right_click(&mut h, at);
    h.get_by_label("Hide the group").click();
    settle(&mut h);
    let looks = &h.state().workspace.document().looks;
    assert!(
        ids.iter()
            .all(|id| looks[id].hidden && looks[id].folder == "Group 1")
    );
    let at = row(&h, "Group 1");
    right_click(&mut h, at);
    h.get_by_label("Show the group").click();
    settle(&mut h);

    // Deleted from the menu of a row.
    h.state_mut().workspace.selection.clear();
    settle(&mut h);
    let at = row(&h, "Body 2");
    right_click(&mut h, at);
    h.get_by_label("Delete").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
}

#[test]
fn a_sketch_in_use_is_not_deleted_and_a_free_one_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(&mut h, "sketch.new", serde_json::json!({"plane": "xy"}));
    add_step(&mut h, "sketch.new", serde_json::json!({"plane": "xz"}));
    let first = h.state().workspace.document().steps[0].id;
    let second = h.state().workspace.document().steps[1].id;
    add_step(
        &mut h,
        "sketch.rectangle",
        serde_json::json!({"sketch": format!("s{}", first.0), "corner": [0, 0], "opposite": [10, 10]}),
    );
    add_step(
        &mut h,
        "model.extrude",
        serde_json::json!({"sketch": format!("s{}", first.0), "distance": 5}),
    );
    let has = |h: &Harness<'static, ShapeItApp>, id| {
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .any(|s| s.id == id)
    };
    h.state_mut().delete_objects(vec![first]);
    settle(&mut h);
    assert_eq!(h.state().notices.len(), 1);
    assert!(has(&h, first));
    h.state_mut().delete_objects(vec![second]);
    settle(&mut h);
    assert!(!has(&h, second));
}

#[test]
fn variants_are_listed_copied_and_deleted_even_the_one_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    h.get_by_label("+ Variant").click();
    settle(&mut h);
    h.get_by_label("Actions of variant B").click();
    h.run();
    h.get_by_label("Copy").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().variants.len(), 3);
    assert_eq!(h.state().workspace.document().variant, 3);
    // The one in use goes too, after asking.
    h.get_by_label("Actions of variant C").click();
    h.run();
    h.get_by_label("Delete variant").click();
    h.run();
    h.get_by_label("Delete for good?").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().variants.len(), 2);
}

#[test]
fn menus_and_dialogs_fit_a_small_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.settings.toolbar = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(640.0, 480.0))
        .build_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app);
    settle(&mut h);
    h.get_by_label("Close").click_accesskit();
    settle(&mut h);
    // The longest menu: grouped, and no taller than the window.
    h.get_by_label("Model").click();
    h.run();
    let groups = h.get_by_label_contains("Faces and edges");
    assert!(groups.rect().bottom() <= 480.0, "{:?}", groups.rect());
    h.key_press(egui::Key::Escape);
    h.run();
    // A tall dialog stays inside the window and leaves by Esc.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::OpenSettings);
    h.run();
    h.run();
    let dialog = h.get_by_label("Settings").rect();
    assert!(
        dialog.top() >= 0.0 && dialog.bottom() <= 480.0,
        "{dialog:?}"
    );
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Settings").is_none());
}

#[test]
fn the_start_screen_fills_the_window_and_leaves_with_the_first_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    // Its own pages; no panels of the workspace behind it.
    h.get_by_label("Where do we start?");
    assert!(h.query_by_label("3D view").is_none());
    h.get_all_by_label("Lessons").next().unwrap().click();
    h.run();
    assert!(h.query_by_label("Game die").is_none());
    h.get_all_by_label("Start").next().unwrap().click();
    h.run();
    h.get_by_label("Game die");
    // Settings over it keep it; a command on the model puts it away.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::OpenSettings);
    h.run();
    assert!(!h.state().start_closed);
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_label("New sketch").click();
    settle(&mut h);
    assert!(h.state().sketch.is_some());
    assert!(h.state().start_closed);
    h.get_by_label("3D view");
}

#[test]
fn the_view_is_cut_open_and_the_cut_is_picked_through_and_carried() {
    use crate::picking::{self, Filter, View};
    use shapeit_render::glam::DVec3;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    for at in [[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]] {
        add_step(
            &mut h,
            "model.box",
            serde_json::json!({"size": [20, 20, 10], "at": at}),
        );
    }
    h.state_mut().start_closed = true;
    h.state_mut().run_command(&ctx, CommandId::ViewTop);
    h.run();
    h.state_mut().run_command(&ctx, CommandId::ViewFrame);
    settle(&mut h);
    let camera = h.state().viewport.camera;
    let view = || View {
        camera: &camera,
        width: 800.0,
        height: 600.0,
    };
    let steps: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    let centre = view().project(DVec3::new(10.0, 10.0, 40.0)).unwrap();
    let under = |h: &Harness<'_, ShapeItApp>| {
        picking::at(&h.state().workspace, view(), centre, Filter::Bodies).map(|(b, _)| b)
    };
    assert_eq!(under(&h), Some(steps[1]), "the upper box is in front");

    // Cut across Z below the upper box: the lower one is what is picked.
    h.key_press(egui::Key::X);
    h.run();
    assert!(h.state().workspace.section.is_some());
    h.get_by_label("Z").click();
    h.run();
    let cut = h.state().workspace.section.unwrap();
    assert_eq!(cut.axis(), Some(2));
    assert_eq!(cut.position(), 20.0);
    assert_eq!(under(&h), Some(steps[0]), "the side toward the eye goes");
    // The other side keeps only the upper one.
    h.get_by_label("Other side").click();
    h.run();
    assert_eq!(under(&h), Some(steps[1]));

    // The arrow carries the plane: seen from the front, dragging it up.
    h.state_mut().run_command(&ctx, CommandId::ViewFront);
    h.run();
    h.get_by_label("Other side").click();
    h.run();
    let before = h.state().workspace.section.unwrap().position();
    let grip = h.get_by_label("Move the cutting plane").rect().center();
    h.hover_at(grip);
    h.run();
    h.drag_at(grip);
    h.run();
    h.hover_at(grip - egui::vec2(0.0, 40.0));
    h.run();
    h.drop_at(grip - egui::vec2(0.0, 40.0));
    h.run();
    let after = h.state().workspace.section.unwrap().position();
    assert!(after > before + 1.0, "{before} -> {after}");

    h.get_by_label("Close the section").click();
    h.run();
    assert!(h.state().workspace.section.is_none());
}

#[test]
fn only_the_selection_is_shown_or_the_rest_seen_through() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    for at in [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]] {
        add_step(
            &mut h,
            "model.box",
            serde_json::json!({"size": [20, 20, 10], "at": at}),
        );
    }
    h.state_mut().start_closed = true;
    h.state_mut().workspace.selection.clear();
    h.run();
    // Nothing picked: a note says what to do.
    h.key_press(egui::Key::I);
    h.run();
    assert!(h.state().workspace.isolation.is_none());

    let first = h.state().workspace.document().steps[0].id;
    let second = h.state().workspace.document().steps[1].id;
    h.state_mut().workspace.selection = vec![first];
    h.key_press(egui::Key::I);
    h.run();
    assert!(h.state().workspace.left_out(second));
    assert!(!h.state().workspace.left_out(first));
    // What is left out does not count when the view is fitted.
    h.state_mut().workspace.selection.clear();
    let (lo, hi) = h.state().workspace.frame_bounds().unwrap();
    assert!((hi.x - lo.x - 20.0).abs() < 1e-3, "{lo} {hi}");
    let palette =
        shapeit_ui_kit::Palette::resolve(&shapeit_ui_kit::builtin_themes()[0], "blue").unwrap();
    let shown = |h: &Harness<'_, ShapeItApp>, palette: &shapeit_ui_kit::Palette| {
        crate::viewport::ViewportPanel::meshes(&h.state().workspace, palette, false)
            .0
            .len()
    };
    let hidden = shown(&h, &palette);
    // The same bodies seen through, then everything back.
    h.key_press(egui::Key::O);
    h.run();
    assert!(h.state().workspace.isolation.as_ref().unwrap().ghost);
    assert_eq!(shown(&h, &palette), hidden + 1);
    h.get_by_label("Show everything").click();
    h.run();
    assert!(h.state().workspace.isolation.is_none());
}

#[test]
fn the_view_flies_to_a_face_and_turns_round_what_is_dragged() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 10]}),
    );
    h.state_mut().start_closed = true;
    h.state_mut().workspace.selection.clear();
    h.run();
    // Nothing picked: the view stays.
    let before = h.state().viewport.camera;
    h.key_press(egui::Key::N);
    h.run();
    // Not turned; the target may shift as a notice takes room from the view.
    let after = h.state().viewport.camera;
    assert_eq!(
        (after.yaw, after.pitch, after.distance),
        (before.yaw, before.pitch, before.distance)
    );

    let body = h.state().workspace.document().steps[0].id;
    let mesh = h.state().workspace.built.meshes[&body].clone();
    let top = mesh
        .face_roots()
        .find(|&k| (crate::picking::face_point(&mesh, k).unwrap()[2] - 10.0).abs() < 1e-6)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Face(top))), false);
    // With smooth motion on, the view gets there in a few frames.
    h.state_mut().animations_allowed = true;
    h.run_steps(1);
    h.state_mut().run_command(&ctx, CommandId::ViewNormalTo);
    h.run_steps(1);
    let half = h.state().viewport.camera.pitch;
    assert!(half < 1.5, "{half}");
    h.run_steps(6);
    let pitch = h.state().viewport.camera.pitch;
    assert!(
        (pitch - std::f64::consts::FRAC_PI_2).abs() < 1e-3,
        "{pitch}"
    );
}

#[test]
fn objects_are_copied_and_pasted_and_a_ctrl_drag_leaves_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 10]}),
    );
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10], "at": [30, 0, 0]}),
    );
    h.state_mut().start_closed = true;
    let ids: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    h.state_mut().workspace.selection = ids.clone();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::C);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::V);
    settle(&mut h);
    let state = h.state();
    assert_eq!(state.workspace.built.meshes.len(), 4);
    assert_eq!(state.workspace.selection.len(), 2);
    // Both set aside by the same step: they keep their places.
    let x = |id| state.workspace.built.mass[&id].min[0];
    let copies = state.workspace.selection.clone();
    assert_eq!(x(copies[1]) - x(copies[0]), 30.0);
    assert!(x(copies[0]) >= 40.0, "{}", x(copies[0]));
    // One undo takes both away.
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);

    // Ctrl held as the arrow is taken: a copy, not a move.
    h.state_mut().workspace.selection = vec![ids[0]];
    h.state_mut().viewport.copy_held = true;
    h.state_mut()
        .handle_event(crate::viewport::HandleEvent::Start(
            crate::handles::Grip::Move {
                body: ids[0],
                axis: 0,
            },
        ));
    h.state_mut()
        .handle_event(crate::viewport::HandleEvent::Drag(50.0));
    settle(&mut h);
    h.state_mut()
        .handle_event(crate::viewport::HandleEvent::End);
    settle(&mut h);
    let state = h.state();
    assert_eq!(state.workspace.built.meshes.len(), 3);
    assert_eq!(state.workspace.built.mass[&ids[0]].min[0], 0.0);
}

#[test]
fn the_ruler_measures_between_two_picks_and_hidden_things_are_listed() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 10]}),
    );
    h.state_mut().start_closed = true;
    h.state_mut().workspace.selection.clear();
    h.run();
    let body = h.state().workspace.document().steps[0].id;
    h.key_press(Key::U);
    h.run();
    h.get_by_label("Ruler: click the first point, edge or face. Esc leaves.");
    for k in [0, 1] {
        h.state_mut().pick(Some((body, Part::Face(k))), false);
    }
    h.run();
    assert_eq!(h.state().workspace.parts.len(), 2);
    h.state_mut().pick(Some((body, Part::Face(2))), false);
    assert_eq!(h.state().workspace.parts, vec![(body, Part::Face(2))]);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().ruler);

    // Alt and a click on the middle of the box: the near face, the far one
    // and whatever lies between are all offered.
    h.state_mut().workspace.parts.clear();
    h.state_mut().workspace.selection.clear();
    h.run();
    let at = h.get_by_label("3D view").rect().center();
    h.state_mut()
        .list_under(at, vec![(body, Part::Face(0)), (body, Part::Face(1))]);
    h.run();
    h.get_by_label("Body 1 · face 2").click();
    h.run();
    assert_eq!(h.state().workspace.parts, vec![(body, Part::Face(1))]);
    assert!(h.state().under.is_none());

    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::ViewFrame);
    settle(&mut h);
    let camera = h.state().viewport.camera;
    let view = crate::picking::View {
        camera: &camera,
        width: 800.0,
        height: 600.0,
    };
    let middle = view
        .project(shapeit_render::glam::DVec3::new(10.0, 10.0, 5.0))
        .unwrap();
    let found = crate::picking::under(&h.state().workspace, view, middle);
    let faces = found
        .iter()
        .filter(|(_, p)| matches!(p, Part::Face(_)))
        .count();
    assert_eq!(faces, 2, "{found:?}");
}

#[test]
fn the_right_button_opens_a_wheel_of_what_suits_the_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().start_closed = true;
    h.run();
    let at = h.get_by_label("3D view").rect().center();
    right_click(&mut h, at);
    h.get_by_label("Wheel: Box");
    h.get_by_label("Wheel: Sketch");
    // A click on the wheel does it and puts the menu away.
    h.get_by_label("Wheel: Box").click();
    h.run();
    assert!(h.state().viewport.placing.is_some());
    assert!(h.query_by_label("Wheel: Sketch").is_none());
}

#[test]
fn the_sheet_of_keys_changes_them_and_the_new_key_works() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().start_closed = true;
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::Slash);
    h.run();
    h.get_by_label("Keys of Ruler").scroll_to_me();
    h.run();
    h.get_by_label("Keys of Ruler").click();
    h.run();
    // B takes the ruler; S, which it takes next, leaves its old owner.
    h.key_press(Key::B);
    h.run();
    assert_eq!(h.state().settings.keys["view.measure"], "B");
    h.get_by_label("Keys of Ruler").scroll_to_me();
    h.run();
    h.get_by_label("Keys of Ruler").click();
    h.run();
    h.key_press(Key::S);
    h.run();
    assert_eq!(h.state().shortcut(CommandId::NewSketch), None);
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::S);
    h.run();
    assert!(h.state().ruler);
    assert!(h.state().sketch.is_none());
}

#[test]
fn the_interface_is_scaled_and_tools_are_taken_off_the_rail() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(dir.path());
    app.settings.toolbar = true;
    let mut h = harness(app);
    h.state_mut().start_closed = true;
    h.run();
    h.get_by_label("Fillet").click_secondary();
    h.run();
    h.get_by_label("Take off the rail").click();
    h.run();
    assert!(h.query_by_label("Fillet").is_none());
    assert_eq!(h.state().settings.hidden_tools, ["model.fillet"]);
    h.get_by_label("Chamfer").click_secondary();
    h.run();
    h.get_by_label("Bring back removed tools").click();
    h.run();
    h.get_by_label("Fillet");

    h.state_mut().settings.ui_scale = 150;
    h.run_steps(2);
    assert!((h.ctx.zoom_factor() - 1.5).abs() < 1e-3);
}

#[test]
fn a_deletion_is_offered_back_and_steps_are_moved_in_the_history() {
    use crate::timeline::TimelineAction;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 10]}),
    );
    add_step(
        &mut h,
        "model.sphere",
        serde_json::json!({"radius": 5, "at": [40, 0, 0]}),
    );
    h.state_mut().start_closed = true;
    let ids: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    h.state_mut().delete_objects(vec![ids[0]]);
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    h.get_by_label("Deleted.");
    h.get_all_by_label("Undo").last().unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
    assert!(h.query_by_label("Deleted.").is_none());

    // The sphere's step goes before the box's.
    h.state_mut()
        .timeline_action(TimelineAction::Move(ids[1], ids[0]));
    settle(&mut h);
    let order: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(order, [ids[1], ids[0]]);
    h.get_by_label("Step moved.");
    assert_eq!(h.state().workspace.document().touched(ids[0]), [ids[0]]);
}

#[test]
fn a_pattern_is_spaced_and_counted_by_its_arrows() {
    use crate::handles::Grip;
    use crate::viewport::HandleEvent;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    h.state_mut().start_closed = true;
    let body = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.select(Some(body), false);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Pattern);
    settle(&mut h);
    // Three arrows for the spacing and one past the last copy.
    assert_eq!(h.state().viewport.card_handles.len(), 4);

    // The arrow of another axis turns the row and spaces it.
    fn take(h: &mut Harness<'static, ShapeItApp>, wanted: fn(&Grip) -> bool, moved: f64) {
        let grip = h
            .state()
            .viewport
            .card_handles
            .iter()
            .map(|a| a.grip.clone())
            .find(wanted)
            .unwrap();
        h.state_mut().handle_event(HandleEvent::Start(grip));
        h.state_mut().handle_event(HandleEvent::Drag(moved));
        h.state_mut().handle_event(HandleEvent::End);
        settle(h);
    }
    take(&mut h, |g| matches!(g, Grip::Spacing { axis: 1, .. }), 30.0);
    let card = h.state().feature.as_ref().unwrap();
    assert_eq!((card.world_axis, card.distance.as_str()), (1, "30"));

    take(&mut h, |g| matches!(g, Grip::Count { .. }), 60.0);
    let card = h.state().feature.as_ref().unwrap();
    let before: f64 = 2.0;
    assert!(card.count.parse::<f64>().unwrap() > before);
    assert!(card.error.is_none(), "{:?}", card.error);
}

#[test]
fn a_button_held_still_lists_what_lies_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [40, 40, 10]}),
    );
    h.state_mut().start_closed = true;
    settle(&mut h);
    let rect = h.state().viewport.last.as_ref().unwrap().0;
    let at = rect.center();
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(60);
    assert!(h.state().under.is_some());
    h.drop_at(at);
    h.run_steps(3);
    // The release is not a click on top of the list.
    assert!(h.state().under.is_some());
    assert!(h.state().workspace.selection.is_empty());
}

#[test]
fn a_failed_step_is_turned_off_from_the_line_that_says_so() {
    use crate::timeline::TimelineAction;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    add_step(
        &mut h,
        "model.move",
        serde_json::json!({"bodies": ["b1"], "offset": [5, 0, 0]}),
    );
    h.state_mut().start_closed = true;
    let first = h.state().workspace.document().steps[0].id;
    h.state_mut().timeline_action(TimelineAction::Delete(first));
    settle(&mut h);
    assert!(!h.state().workspace.built.errors.is_empty());
    h.get_by_label("Turn the step off").click();
    settle(&mut h);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_step_of_the_history_has_a_picture() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    h.state_mut().start.pictures = true;
    let ctx = h.ctx.clone();
    let palette = h.state().palette(&ctx);
    let started = std::time::Instant::now();
    while h.state_mut().step_picture(&ctx, &palette, 0).is_none() {
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.run_steps(1);
    }
    // There is no step past the last.
    assert!(h.state_mut().step_picture(&ctx, &palette, 1).is_none());
}

#[test]
fn a_sketch_is_started_on_the_cut() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 10]}),
    );
    h.state_mut().start_closed = true;
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::ViewSection);
    settle(&mut h);
    h.get_by_label("Sketch on the cut").click();
    settle(&mut h);
    assert!(h.state().sketch.is_some());
}

/// Edges of the welded triangles that are not shared by exactly two.
fn open_edges(mesh: &shapeit_core::Mesh) -> usize {
    let key = |i: u32| mesh.positions[i as usize].map(|v| (v * 1e3).round() as i64);
    let mut uses = std::collections::BTreeMap::new();
    for t in mesh.indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            if a != b {
                *uses.entry(if a < b { (a, b) } else { (b, a) }).or_insert(0) += 1;
            }
        }
    }
    uses.values().filter(|n| **n != 2).count()
}

/// The actions that broke in the first trial: a rounding far too big for
/// its cube, holes from every side of it, crossing inside, then one of them
/// moved, widened and filled again.
#[test]
fn what_broke_in_the_trial_stays_fixed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let volume = |h: &Harness<'static, ShapeItApp>| {
        h.state()
            .workspace
            .built
            .mass
            .values()
            .next()
            .unwrap()
            .volume
    };
    let sound = |h: &Harness<'static, ShapeItApp>| {
        let built = &h.state().workspace.built;
        assert!(built.errors.is_empty(), "{:?}", built.errors);
        assert_eq!(built.meshes.len(), 1);
        let mesh = built.meshes.values().next().unwrap();
        let step = h
            .state()
            .workspace
            .document()
            .steps
            .last()
            .unwrap()
            .operation
            .clone();
        assert_eq!(open_edges(mesh), 0, "{step:?}");
    };
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [40, 40, 40]}),
    );
    add_step(
        &mut h,
        "model.fillet",
        serde_json::json!({"body": "b1", "edges": [[20, 0, 40]], "radius": 57}),
    );
    // Said, and the cube is left whole.
    let errors = &h.state().workspace.built.errors;
    assert!(
        errors.len() == 1 && errors[0].1.detail.contains("at most"),
        "{errors:?}"
    );
    assert!((volume(&h) - 64_000.0).abs() < 1.0);
    let failed = h.state().workspace.document().steps[1].id;
    h.state_mut()
        .timeline_action(crate::timeline::TimelineAction::Delete(failed));
    settle(&mut h);

    let faces = [
        [8.0, 6.0, 40.0],
        [8.0, 26.0, 0.0],
        [20.0, 0.0, 20.0],
        [40.0, 24.0, 14.0],
        [0.0, 20.0, 26.0],
        [32.0, 40.0, 32.0],
    ];
    let mut before = volume(&h);
    for at in faces {
        add_step(
            &mut h,
            "model.hole",
            serde_json::json!({"body": "b1", "at": at, "diameter": 10}),
        );
        sound(&h);
        assert!(volume(&h) < before - 100.0, "the hole at {at:?}");
        before = volume(&h);
    }

    // The hole in the top: wider, moved and filled in.
    let wall = serde_json::json!([13, 6, 37]);
    add_step(
        &mut h,
        "model.offset_faces",
        serde_json::json!({"body": "b1", "faces": [wall], "distance": -0.5}),
    );
    sound(&h);
    assert!(volume(&h) < before);
    before = volume(&h);
    add_step(
        &mut h,
        "model.move_hole",
        serde_json::json!({"body": "b1", "face": [13.5, 6, 37], "by": [2, 0, 0]}),
    );
    sound(&h);
    add_step(
        &mut h,
        "model.delete_faces",
        serde_json::json!({"body": "b1", "faces": [[15.5, 6, 37]]}),
    );
    sound(&h);
    assert!(volume(&h) > before + 100.0);
}

#[test]
fn a_step_that_fails_is_written_to_the_diagnostic_log_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [40, 40, 40]}),
    );
    add_step(
        &mut h,
        "model.fillet",
        serde_json::json!({"body": "b1", "edges": [[20, 0, 40]], "radius": 57}),
    );
    // Another change rebuilds; the same trouble is not said again.
    add_step(&mut h, "model.sphere", serde_json::json!({"radius": 5}));
    let data = Paths::portable_in(dir.path()).data;
    let log = std::fs::read_to_string(crate::diagnostics::path(&data)).unwrap();
    assert_eq!(log.matches("model.fillet").count(), 1, "{log}");
    assert!(log.contains("at most"), "{log}");
}

/// The commands no other test runs: each is run as the menu runs it and
/// leaves its mark. Those that open a system dialog are not here.
#[test]
fn the_remaining_commands_do_what_they_say() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'static, ShapeItApp>, id| {
        h.state_mut().run_command(&ctx, id);
        settle(h);
    };

    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 10]}),
    );
    add_step(
        &mut h,
        "model.cylinder",
        serde_json::json!({"radius": 5, "height": 20, "at": [20, 10, 0]}),
    );
    h.state_mut().start_closed = true;
    let ids: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();

    // Views: each turns the camera somewhere else.
    let mut seen = Vec::new();
    for id in [
        CommandId::ViewBack,
        CommandId::ViewRight,
        CommandId::ViewLeft,
        CommandId::ViewBottom,
        CommandId::ViewIsometric,
    ] {
        run(&mut h, id);
        let camera = h.state().viewport.camera;
        let way = format!("{:?}", (camera.yaw, camera.pitch));
        assert!(!seen.contains(&way), "{id:?}");
        seen.push(way);
    }
    let before = h.state().viewport.camera.projection;
    run(&mut h, CommandId::ViewProjection);
    assert_ne!(h.state().viewport.camera.projection, before);

    // Isolation, and the rest seen through.
    h.state_mut().workspace.select(Some(ids[0]), false);
    run(&mut h, CommandId::ViewIsolate);
    assert!(
        h.state()
            .workspace
            .isolation
            .as_ref()
            .is_some_and(|i| !i.ghost)
    );
    run(&mut h, CommandId::ViewIsolate);
    assert!(h.state().workspace.isolation.is_none());
    run(&mut h, CommandId::ViewSeeThrough);
    assert!(
        h.state()
            .workspace
            .isolation
            .as_ref()
            .is_some_and(|i| i.ghost)
    );
    run(&mut h, CommandId::ViewSeeThrough);

    // Faces in turn from the keyboard.
    run(&mut h, CommandId::NextFace);
    let first = h.state().workspace.parts.clone();
    assert_eq!(first.len(), 1);
    run(&mut h, CommandId::NextFace);
    assert_ne!(h.state().workspace.parts, first);
    run(&mut h, CommandId::PreviousFace);
    assert_eq!(h.state().workspace.parts, first);

    // Naming, copying and pasting.
    h.state_mut().workspace.select(Some(ids[0]), false);
    run(&mut h, CommandId::Rename);
    assert!(h.state().objects_ui.renaming());
    // The old name is selected: what is typed takes its place.
    h.run_steps(2);
    h.event(egui::Event::Text("Shaft".to_owned()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    settle(&mut h);
    h.get_by_label("Shaft");
    run(&mut h, CommandId::Undo);
    h.state_mut().workspace.select(Some(ids[0]), false);
    run(&mut h, CommandId::CopyObjects);
    run(&mut h, CommandId::PasteObjects);
    assert_eq!(h.state().workspace.built.meshes.len(), 3);
    run(&mut h, CommandId::Undo);

    // The bodies together, and one of them turned or mirrored.
    h.state_mut().workspace.select(Some(ids[0]), false);
    h.state_mut().workspace.select(Some(ids[1]), true);
    run(&mut h, CommandId::Intersect);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    run(&mut h, CommandId::Undo);
    for id in [CommandId::RotateBody, CommandId::Mirror] {
        h.state_mut().workspace.select(Some(ids[0]), false);
        run(&mut h, id);
        assert!(h.state().feature.is_some(), "{id:?}");
        h.state_mut()
            .feature_action(crate::feature_card::CardAction::Cancel);
        settle(&mut h);
    }

    // Placing a new shape waits for a click in the view.
    for id in [CommandId::AddCone, CommandId::AddTorus] {
        run(&mut h, id);
        assert!(h.state().viewport.placing.is_some(), "{id:?}");
        run(&mut h, CommandId::Cancel);
    }

    // What cannot be done here says why and changes nothing.
    let steps = h.state().workspace.document().steps.len();
    for id in [
        CommandId::FitScan,
        CommandId::Hem,
        CommandId::Fold,
        CommandId::SheetCut,
    ] {
        h.state_mut().workspace.select(None, false);
        let said = h.state().notices.len();
        run(&mut h, id);
        assert!(h.state().notices.len() > said, "{id:?}");
    }
    assert_eq!(h.state().workspace.document().steps.len(), steps);
}

#[test]
fn an_empty_sketch_says_nothing_about_being_defined() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    assert!(h.state().sketch.is_some());
    assert!(h.query_by_label("Fully defined").is_none());
}

#[test]
fn a_shape_placed_on_a_side_face_stands_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 20]}),
    );
    h.state_mut().run_command(&ctx, CommandId::AddCylinder);
    h.state_mut()
        .place(Some(([20.0, 10.0, 10.0], [1.0, 0.0, 0.0])));
    settle(&mut h);
    let document = h.state().workspace.document();
    assert_eq!(document.steps.len(), 3);
    let cylinder = document.steps[1].id;
    let mesh = &h.state().workspace.built.meshes[&cylinder];
    let lowest = mesh.positions.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
    let highest = mesh.positions.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    assert!((lowest - 20.0).abs() < 1e-3, "{lowest}");
    assert!(highest > 25.0);
}

#[test]
fn a_sketch_on_a_face_goes_with_the_face() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 20]}),
    );
    add_step(
        &mut h,
        "sketch.new",
        serde_json::json!({"face": "b1.f0", "origin": [10, 10, 20], "normal": [0, 0, 1]}),
    );
    let sketch = h.state().workspace.document().steps[1].id;
    add_step(
        &mut h,
        "sketch.circle",
        serde_json::json!({"sketch": "s2", "center": [0, 0], "radius": 3}),
    );
    add_step(
        &mut h,
        "model.extrude",
        serde_json::json!({"sketch": "s2", "distance": 5, "combine": "new"}),
    );
    let boss = h.state().workspace.document().steps[2].id;
    let bottom = |h: &Harness<'static, ShapeItApp>| {
        h.state().workspace.built.meshes[&boss]
            .positions
            .iter()
            .map(|p| p[2])
            .fold(f32::MAX, f32::min)
    };
    assert!((bottom(&h) - 20.0).abs() < 1e-3);
    let height = |h: &Harness<'static, ShapeItApp>| {
        h.state().workspace.sketch_of(sketch).unwrap().plane.origin[2]
    };
    assert!((height(&h) - 20.0).abs() < 1e-6);
    h.state_mut().workspace.change("taller", |document| {
        if let shapeit_document::Operation::Primitive { primitive, .. } =
            &mut document.steps[0].operation
        {
            *primitive = shapeit_core::Primitive::Box {
                size: [20.0, 20.0, 35.0],
            };
        }
    });
    settle(&mut h);
    assert!((height(&h) - 35.0).abs() < 1e-6, "{}", height(&h));
    // And what was pulled from it.
    assert!((bottom(&h) - 35.0).abs() < 1e-3, "{}", bottom(&h));
}

#[test]
fn the_text_tool_writes_outlines_into_the_sketch() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.key_press(Key::W);
    h.run_steps(2);
    let middle = h.state().viewport.last.as_ref().unwrap().0.center();
    h.hover_at(middle);
    h.run_steps(2);
    h.drag_at(middle);
    h.drop_at(middle);
    h.run_steps(3);
    assert!(h.state().sketch.as_ref().unwrap().lettering.is_some());
    h.get_by_label("Words").type_text("OK");
    h.run_steps(2);
    h.get_by_label("Add text").click();
    settle(&mut h);
    let step = h.state().sketch.as_ref().unwrap().step;
    let sketch = h.state().workspace.sketch_of(step).unwrap();
    assert!(sketch.even_odd && sketch.curves.len() > 20);
}

#[test]
fn the_text_tool_takes_its_place_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.key_press(Key::W);
    h.run_steps(2);
    h.event(egui::Event::Text("15;-7".to_owned()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    let lettering = h.state().sketch.as_ref().unwrap().lettering.as_ref();
    assert_eq!(lettering.map(|l| l.0), Some([15.0, -7.0]));
}

#[test]
fn a_line_in_space_is_drawn_by_clicks() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::SpaceLine);
    h.run_steps(2);
    let middle = h.state().viewport.last.as_ref().unwrap().0.center();
    for at in [middle, middle + egui::vec2(120.0, 0.0)] {
        h.hover_at(at);
        h.run_steps(2);
        h.drag_at(at);
        h.drop_at(at);
        h.run_steps(3);
    }
    assert_eq!(h.state().viewport.path.as_ref().map(Vec::len), Some(2));
    // A corner straight up, as a click with Shift would give.
    let [x, y, _] = h.state().viewport.path.as_ref().unwrap()[1];
    h.state_mut().path_point([x, y, 30.0]);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(h.state().viewport.path.is_none());
    let document = h.state().workspace.document();
    let shapeit_document::Operation::SpaceSketch { sketch } = &document.steps[0].operation else {
        panic!("a sketch in space");
    };
    assert_eq!(sketch.curves.len(), 2);
}

#[test]
fn a_template_starts_a_document_with_its_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().start_closed = false;
    settle(&mut h);
    h.get_by_label("For 3D printing").click();
    settle(&mut h);
    let document = h.state().workspace.document();
    assert_eq!(document.variables.len(), 3);
    assert!(document.steps.is_empty() && h.state().start_closed);
    for index in 0..crate::templates::COUNT {
        let made = crate::templates::document(index);
        let (_, wrong) = shapeit_document::variables::values(&made);
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}

/// Picks `parts` of `body`, runs `id` and returns the step it made.
fn take_datum(
    h: &mut egui_kittest::Harness<'static, ShapeItApp>,
    body: shapeit_document::StepId,
    parts: Vec<shapeit_document::commands::Part>,
    id: shapeit_commands::CommandId,
) -> shapeit_document::Operation {
    h.state_mut().workspace.parts = parts.into_iter().map(|p| (body, p)).collect();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, id);
    settle(h);
    let steps = &h.state().workspace.document().steps;
    steps.last().unwrap().operation.clone()
}

#[test]
fn a_plane_and_an_axis_are_taken_from_the_selection() {
    use shapeit_commands::CommandId;
    use shapeit_document::Operation;
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Close").click();
    settle(&mut h);
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({ "size": [20, 20, 10] }),
    );
    let body = h.state().workspace.document().steps[0].id;
    let mesh = &h.state().workspace.built.meshes[&body];
    let top: Vec<usize> = (0..mesh.corners().len())
        .filter(|&k| (mesh.corners()[k][2] - 10.0).abs() < 1e-3)
        .take(3)
        .collect();
    let ends: Vec<usize> = mesh
        .face_roots()
        .filter(|&k| mesh.face_info(k).normal[2].abs() > 0.9)
        .collect();
    match take_datum(
        &mut h,
        body,
        top.iter().map(|&k| Part::Vertex(k)).collect(),
        CommandId::ConstructionPlane,
    ) {
        Operation::Plane { plane } => assert!((plane.origin[2] - 10.0).abs() < 1e-6),
        other => panic!("{other:?}"),
    }
    match take_datum(
        &mut h,
        body,
        ends.iter().map(|&k| Part::Face(k)).collect(),
        CommandId::ConstructionPlane,
    ) {
        Operation::Plane { plane } => {
            assert!((plane.origin[2] - 5.0).abs() < 1e-6, "{plane:?}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        take_datum(
            &mut h,
            body,
            top.iter().take(2).map(|&k| Part::Vertex(k)).collect(),
            CommandId::ConstructionAxis,
        ),
        Operation::Axis { .. }
    ));
}

/// The corners of the sketch being drawn, in its own coordinates.
fn sketch_corners(h: &Harness<'static, ShapeItApp>) -> ([f64; 2], [f64; 2]) {
    let step = h.state().sketch.as_ref().unwrap().step;
    let sketch = h.state().workspace.sketch_of(step).unwrap();
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in &sketch.points {
        for i in 0..2 {
            min[i] = min[i].min(p.at[i]);
            max[i] = max[i].max(p.at[i]);
        }
    }
    (min, max)
}

/// Where a point of the sketch being drawn is on the screen.
fn on_screen(h: &Harness<'static, ShapeItApp>, p: [f64; 2]) -> egui::Pos2 {
    let step = h.state().sketch.as_ref().unwrap().step;
    let sketch = h.state().workspace.sketch_of(step).unwrap();
    let (rect, _) = h.state().viewport.last.clone().unwrap();
    let world = shapeit_render::glam::DVec3::from_array(sketch.plane.to_world(p));
    let at = h
        .state()
        .viewport
        .camera
        .project(world, f64::from(rect.width()), f64::from(rect.height()))
        .unwrap();
    rect.center() + egui::vec2(at.x as f32, at.y as f32)
}

#[test]
fn a_sketch_is_laid_on_a_front_plane_and_its_shape_is_moved_by_dragging() {
    use shapeit_sketch::PlaneSource;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.get_by_label("XZ").click();
    settle(&mut h);
    h.run_steps(40);
    let step = h.state().sketch.as_ref().unwrap().step;
    let sketch = h.state().workspace.sketch_of(step).unwrap();
    assert_eq!(sketch.plane.source, PlaneSource::Xz);

    h.state_mut().sketch_action(crate::sketch_mode::SketchAction::Run(
        "sketch.rectangle",
        serde_json::json!({"sketch": format!("s{}", step.0), "corner": [0, 0], "opposite": [20, 10]}),
    ));
    h.key_press(egui::Key::S);
    h.run_steps(3);
    // Grabbed by an edge, the whole rectangle goes.
    let from = on_screen(&h, [6.0, 0.0]);
    let to = on_screen(&h, [16.0, 5.0]);
    h.drag_at(from);
    h.run_steps(2);
    h.hover_at(from.lerp(to, 0.5));
    h.run_steps(2);
    h.hover_at(to);
    h.run_steps(2);
    h.drop_at(to);
    h.run_steps(3);
    let (min, max) = sketch_corners(&h);
    assert!(
        (min[0] - 10.0).abs() < 0.6 && (min[1] - 5.0).abs() < 0.6,
        "{min:?}"
    );
    assert!((max[0] - min[0] - 20.0).abs() < 1e-6, "{max:?}");
}

#[test]
fn a_click_on_a_body_leaves_the_sketch_and_chooses_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [20, 20, 20]}),
    );
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run_steps(40);
    h.key_press(egui::Key::S);
    h.run_steps(3);
    assert!(h.state().sketch.is_some());
    assert!(h.state().sketch_grid().is_some());

    // Looked at from above, the middle of the box's top.
    let at = on_screen(&h, [8.0, 8.0]);
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.drop_at(at);
    h.run_steps(3);
    assert!(h.state().sketch.is_none());
    assert!(h.state().sketch_grid().is_none());
    assert_eq!(h.state().workspace.parts.len(), 1);
}

#[test]
fn a_sketch_opened_again_closes_the_card_that_showed_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(&mut h, "sketch.new", serde_json::json!({}));
    add_step(
        &mut h,
        "sketch.circle",
        serde_json::json!({"sketch": "s1", "center": [0, 0], "radius": 5}),
    );
    h.state_mut().start_sweep(false);
    h.run_steps(3);
    assert!(h.state().feature.is_some());
    let step = h.state().workspace.document().steps[0].id;
    h.state_mut().edit_sketch(step);
    h.run_steps(3);
    assert!(h.state().feature.is_none());
    assert!(h.state().sketch.is_some());
}

#[test]
fn a_hole_is_put_where_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    h.state_mut()
        .checked_step(
            "model.box",
            &serde_json::json!({"size": [200, 100, 50]}),
            "x",
        )
        .unwrap();
    settle(&mut h);
    let body = h.state().workspace.document().steps[0].id;
    let top = {
        let mesh = &h.state().workspace.built.meshes[&body];
        (0..64)
            .find(|&k| mesh.face_info(k).normal[2] > 0.5)
            .unwrap()
    };
    h.state_mut().workspace.parts = vec![(body, shapeit_document::commands::Part::Face(top))];
    h.state_mut().start_hole();
    settle(&mut h);
    let card = h.state_mut().feature.as_mut().unwrap();
    let spot = card.spot.as_mut().unwrap();
    assert_eq!(spot.axes, [0, 1]);
    spot.text = ["30".into(), "40".into()];
    let (command, args) = card.command();
    assert_eq!(command, "model.hole");
    assert_eq!(args["at"], serde_json::json!([30.0, 40.0, 50.0]));
}

#[test]
fn a_step_is_reopened_and_changed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    h.state_mut()
        .checked_step(
            "model.box",
            &serde_json::json!({"size": [200, 100, 50]}),
            "x",
        )
        .unwrap();
    h.state_mut()
        .checked_step(
            "model.hole",
            &serde_json::json!({"body": "b1", "at": [100, 50, 50], "diameter": 10}),
            "x",
        )
        .unwrap();
    settle(&mut h);
    let hole = h.state().workspace.document().steps[1].id;
    h.state_mut()
        .timeline_action(crate::timeline::TimelineAction::Edit(hole));
    settle(&mut h);
    // The diameter is the first of the step's numbers after its centre.
    let shown = h
        .query_all_by_role(egui::accesskit::Role::SpinButton)
        .count();
    assert_eq!(shown, 4);
    h.get_by_label("Diameter").focus();
    h.run();
    h.event(egui::Event::Text("30".into()));
    h.step();
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let shapeit_document::Operation::Hole { hole, .. } =
        &h.state().workspace.document().steps[1].operation
    else {
        panic!("the step is no longer a hole");
    };
    assert!((hole.diameter - 30.0).abs() < 1e-9, "{}", hole.diameter);
    assert_eq!(h.state().workspace.document().steps.len(), 2);
}

#[test]
fn typing_a_size_keeps_the_body_picked() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    h.state_mut()
        .checked_step(
            "model.cylinder",
            &serde_json::json!({"radius": 10, "height": 20}),
            "x",
        )
        .unwrap();
    settle(&mut h);
    let id = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = vec![id];
    settle(&mut h);
    h.get_by_label("Radius").focus();
    h.run();
    // Typed digit by digit: nothing changes until Enter, then one step of
    // the history.
    let before = h.state().workspace.editor.revision();
    for digit in ["3", "0"] {
        h.event(egui::Event::Text(digit.into()));
        h.step();
    }
    assert_eq!(h.state().workspace.editor.revision(), before);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().workspace.selection, vec![id]);
    assert_eq!(h.state().workspace.editor.revision(), before + 1);
}

#[test]
fn a_quickly_drawn_box_starts_where_the_button_went_down() {
    let (mut h, _dir, _camera) = picking_scene();
    let rect = h.state().viewport.last.as_ref().unwrap().0;
    // Press on one side of everything, then jump to the other in one move.
    let from = rect.min + egui::vec2(5.0, 5.0);
    let to = rect.max - egui::vec2(5.0, 60.0);
    h.event(egui::Event::PointerMoved(from));
    h.run();
    for (at, pressed) in [(from, true), (to, false)] {
        if !pressed {
            h.event(egui::Event::PointerMoved(at));
            h.run();
        }
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        h.run();
    }
    settle(&mut h);
    assert_eq!(h.state().workspace.selection.len(), 1);
}

#[test]
fn saving_with_a_card_open_writes_what_the_card_says() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut()
        .checked_step("model.box", &serde_json::json!({"size": [20, 20, 20]}), "x")
        .unwrap();
    settle(&mut h);
    let path = dir.path().join("card.shapeit");
    assert!(h.state_mut().save_at(&path));
    let body = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.select(Some(body), false);
    h.state_mut().run_command(&ctx, CommandId::Pattern);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    // The preview is in the document; a card that is wrong stops the save.
    h.state_mut().feature.as_mut().unwrap().error = Some("wrong".into());
    h.state_mut().run_command(&ctx, CommandId::Save);
    assert!(h.state().feature.is_some());
    assert_eq!(shapeit_document::file::load(&path).unwrap().steps.len(), 1);
    // A sound one is confirmed, then saved.
    h.state_mut().feature.as_mut().unwrap().error = None;
    h.state_mut().run_command(&ctx, CommandId::Save);
    h.state_mut().workspace.finish_saving();
    assert!(h.state().feature.is_none());
    assert_eq!(shapeit_document::file::load(&path).unwrap().steps.len(), 2);
}

#[test]
fn a_part_is_taken_by_a_click_on_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    // The shared style, as the window sets it every frame.
    let ctx = h.ctx.clone();
    h.state().apply_theme(&ctx);
    h.state_mut().parts.open = true;
    h.run_steps(12);
    h.run_steps(12);
    let name = h.state().tr.tr(shapeit_library::GENERATORS[0].label_key);
    let at = h
        .get_all_by_label(&name)
        .map(|n| n.rect().center())
        .next()
        .unwrap();
    // Down and up within the time a click takes.
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        h.step();
    }
    h.run_steps(8);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
}

#[test]
fn clearances_are_measured_without_holding_up_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    for at in [0.0, 30.0] {
        h.state_mut().workspace.change("Box", |d| {
            d.push(shapeit_document::Operation::Primitive {
                primitive: shapeit_core::Primitive::Box {
                    size: [10.0, 10.0, 10.0],
                },
                at: [at, 0.0, 0.0],
            })
        });
    }
    settle(&mut h);
    h.state_mut().assembly.open = true;
    h.run_steps(8);
    let ask = h.state().tr.tr("assembly-gaps");
    h.get_by_label(&ask).click();
    let none = h.state().tr.tr("assembly-gaps-none");
    for _ in 0..200 {
        h.run_steps(2);
        if h.query_by_label(&none).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the answer never came");
}

#[test]
fn a_sheet_calls_the_parts_as_the_window_does() {
    let dir = tempfile::tempdir().unwrap();
    let app = app_in(dir.path());
    let id = shapeit_document::StepId(1);
    let names = app.sheet_names();
    assert_eq!((names.part)(id), app.object_name(id));
}

#[test]
fn edges_are_gathered_click_by_click_without_shift() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().workspace.change("Box", |d| {
        let c = shapeit_document::commands::command(
            d,
            "model.box",
            &serde_json::json!({"size": [10, 10, 10]}),
        )
        .unwrap();
        shapeit_document::commands::apply(d, c);
    });
    settle(&mut h);
    let body = shapeit_document::StepId(1);
    let w = &mut h.state_mut().workspace;
    let edges: Vec<usize> = {
        let mesh = w.built.meshes.get(&body).unwrap();
        let mut roots: Vec<usize> = (0..mesh.edges.len())
            .filter_map(|k| mesh.edge_root(k))
            .collect();
        roots.sort_unstable();
        roots.dedup();
        roots
    };
    w.pick_part(Some((body, Part::Edge(edges[0]))), false);
    w.pick_part(Some((body, Part::Edge(edges[1]))), false);
    assert_eq!(w.parts.len(), 2);
    // Again on the same edge takes it out; nothing lets go of all.
    w.pick_part(Some((body, Part::Edge(edges[0]))), false);
    assert_eq!(w.parts.len(), 1);
    w.pick_part(None, false);
    assert!(w.parts.is_empty());
}

#[test]
fn choosing_on_the_model_moves_neither_the_view_nor_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().workspace.change("Box", |d| {
        let c = shapeit_document::commands::command(
            d,
            "model.box",
            &serde_json::json!({"size": [10, 10, 10]}),
        )
        .unwrap();
        shapeit_document::commands::apply(d, c);
    });
    settle(&mut h);
    let corner = |h: &Harness<'static, ShapeItApp>| {
        let rect = h.get_by_label("3D view").rect();
        let camera = h.state().viewport.camera;
        let view = crate::picking::View {
            camera: &camera,
            width: f64::from(rect.width()),
            height: f64::from(rect.height()),
        };
        let at = view
            .project(shapeit_render::glam::DVec3::new(10.0, 10.0, 10.0))
            .unwrap();
        (rect, rect.center() + egui::vec2(at.x as f32, at.y as f32))
    };
    let (narrow_before, before) = corner(&h);
    // A click on the model selects it, which fills the panel of properties.
    let on = before + (narrow_before.center() - before) * 0.02;
    h.event(egui::Event::PointerMoved(on));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: on,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run();
    let (narrow_after, after) = corner(&h);
    assert!(!h.state().workspace.selection.is_empty() || !h.state().workspace.parts.is_empty());
    assert_eq!(narrow_before, narrow_after, "the view changed size");
    assert!(before.distance(after) < 2.0, "{before:?} {after:?}");
}

#[test]
fn a_kept_copy_says_how_long_ago_and_at_what_time() {
    use shapeit_i18n::{Language, Localizer};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let tr = Localizer::new(Language::Russian);
    let text = crate::recovery::when(&tr, now);
    let (ago, clock) = text.split_once(" · ").unwrap();
    assert_eq!(ago, crate::recovery::ago(&tr, now));
    // 24.12.2026 10:03, wherever the machine keeps its clock.
    let shape: String = clock
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    assert_eq!(shape, "00.00.0000 00:00", "{text}");
}

#[test]
fn many_failed_steps_leave_the_status_line_one_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let lost = |h: &mut Harness<'static, ShapeItApp>, count: usize| {
        h.state_mut().workspace.change("lost", |d| {
            for _ in 0..count {
                let mut step = d.steps[0].clone();
                step.id = shapeit_document::StepId(100 + d.steps.len() as u64);
                step.operation = shapeit_document::Operation::Move {
                    bodies: vec![shapeit_document::StepId(999)],
                    offset: [1.0, 0.0, 0.0],
                };
                d.steps.push(step);
            }
        });
        settle(h);
    };
    lost(&mut h, 1);
    let view = h.get_by_label("3D view").rect().height();
    assert!(h.query_by_label("All errors (1)").is_none());
    lost(&mut h, 11);
    assert_eq!(h.state().workspace.built.errors.len(), 12);
    assert_eq!(h.get_by_label("3D view").rect().height(), view);
    h.get_by_label("All errors (12)").click();
    settle(&mut h);
    assert!(h.query_all_by_label("Turn the step off").count() > 1);
}

#[test]
fn a_side_panel_is_pulled_wider_and_stays_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    settle(&mut h);
    let edge = h.get_by_label("3D view").rect().left();
    // The edge of the panel, a margin short of where the view starts.
    let at = egui::pos2(edge - 8.0, 400.0);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.hover_at(at + egui::vec2(90.0, 0.0));
    h.step();
    h.drop_at(at + egui::vec2(90.0, 0.0));
    settle(&mut h);
    let now = h.get_by_label("3D view").rect().left();
    assert!(now > edge + 60.0, "{edge} -> {now}");
    // And the width is in the settings for the next start.
    let kept = h.state().settings.layout["objects"].width.unwrap();
    assert!(kept > 330, "{kept}");
}

#[test]
fn the_properties_panel_is_pulled_wider_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    // The panel is there while something is picked.
    let body = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = std::iter::once(body).collect();
    settle(&mut h);
    let edge = h.get_by_label("3D view").rect().right();
    assert!(edge < 1200.0, "no properties panel: {edge}");
    let at = egui::pos2(edge + 8.0, 400.0);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.hover_at(at - egui::vec2(90.0, 0.0));
    h.step();
    h.drop_at(at - egui::vec2(90.0, 0.0));
    settle(&mut h);
    let now = h.get_by_label("3D view").rect().right();
    assert!(now < edge - 60.0, "{edge} -> {now}");
}

#[test]
fn a_kind_of_objects_folds_away_by_its_title() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    // Nothing picked, so the name is written in the tree alone.
    h.state_mut().workspace.selection.clear();
    settle(&mut h);
    h.get_by_label("Body 1");
    // "Objects" is the panel and its tab too: the heading is the lowest.
    let fold = |h: &mut Harness<'static, ShapeItApp>| {
        h.query_all_by_label("Objects")
            .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .unwrap()
            .click();
        // The fold is animated: let it finish.
        h.run_steps(40);
    };
    fold(&mut h);
    assert!(h.query_by_label("Body 1").is_none());
    fold(&mut h);
    h.get_by_label("Body 1");
}

/// The corners of the body the only box of `with_a_box` is.
fn corners_of(h: &Harness<'static, ShapeItApp>, body: shapeit_document::StepId) -> Vec<[f64; 3]> {
    h.state().workspace.built.meshes[&body]
        .corners()
        .iter()
        .map(|p| p.map(f64::from))
        .collect()
}

fn same_point(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn a_body_is_turned_about_a_corner_picked_in_the_view() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let body = h.state().workspace.document().steps[0].id;
    let corner = corners_of(&h, body)[0];
    h.state_mut().workspace.selection = std::iter::once(body).collect();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::RotateBody);
    settle(&mut h);
    h.get_by_label("Pick in the view").click();
    settle(&mut h);
    // The corner is picked where the preview has turned it to: the card
    // takes it as it was.
    let turned = h.state().workspace.built.meshes[&body]
        .corners()
        .iter()
        .position(|p| {
            let p = p.map(f64::from);
            let step = &h.state().workspace.document().steps[1].operation;
            let shapeit_document::Operation::Rotate { about, .. } = step else {
                return false;
            };
            // A quarter turn round Z about the middle.
            let (x, y) = (corner[0] - about[0], corner[1] - about[1]);
            same_point(p, [about[0] - y, about[1] + x, corner[2]])
        })
        .unwrap();
    h.state_mut()
        .pick(Some((body, Part::Vertex(turned))), false);
    settle(&mut h);
    let shapeit_document::Operation::Rotate { about, .. } =
        &h.state().workspace.document().steps[1].operation
    else {
        panic!("a turn");
    };
    assert!(same_point(*about, corner), "{about:?} {corner:?}");
    // What a body turns about stays where it was.
    assert!(corners_of(&h, body).iter().any(|p| same_point(*p, corner)));
    assert_eq!(h.state().workspace.document().steps.len(), 2);
}

#[test]
fn a_body_is_moved_from_one_picked_point_to_another() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let body = h.state().workspace.document().steps[0].id;
    let before = corners_of(&h, body);
    let (from, to) = (before[0], before[before.len() - 1]);
    h.state_mut().workspace.selection = std::iter::once(body).collect();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::MoveBody);
    settle(&mut h);
    let step_of = |h: &Harness<'static, ShapeItApp>| {
        let steps = &h.state().workspace.document().steps;
        match steps.get(1).map(|s| &s.operation) {
            Some(shapeit_document::Operation::Move { offset, .. }) => *offset,
            _ => [0.0; 3],
        }
    };
    h.get_by_label("From point to point").click();
    settle(&mut h);
    for point in [from, to] {
        // Where the preview shows that corner now.
        let offset = step_of(&h);
        let shown = [0, 1, 2].map(|i| point[i] + offset[i]);
        let k = corners_of(&h, body)
            .iter()
            .position(|p| same_point(*p, shown))
            .unwrap();
        h.state_mut().pick(Some((body, Part::Vertex(k))), false);
        settle(&mut h);
    }
    let expected = [0, 1, 2].map(|i| to[i] - from[i]);
    assert!(same_point(step_of(&h), expected), "{:?}", step_of(&h));
    h.get_by_label("Along an axis").click();
    settle(&mut h);
    assert!(h.state().feature.as_ref().unwrap().by_points.is_none());
}

/// Whether every body is handed to the renderer as glass, and the key the
/// renderer keeps its buffers by has changed with it.
fn drawn_as_glass(h: &Harness<'static, ShapeItApp>) -> bool {
    let palette = h.state().palette(&h.ctx);
    let (meshes, _) = crate::viewport::ViewportPanel::meshes(&h.state().workspace, &palette, false);
    meshes.iter().all(|m| m.ghost)
}

#[test]
fn xrays_and_a_clear_body_are_turned_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::ViewXray);
    settle(&mut h);
    assert!(h.state().workspace.xray);
    assert!(drawn_as_glass(&h));
    h.get_by_label("Turn X-ray off").click();
    settle(&mut h);
    assert!(!h.state().workspace.xray);
    assert!(!drawn_as_glass(&h));
    // One body made see-through from its menu in the list.
    let body = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection.clear();
    settle(&mut h);
    h.get_by_label("Body 1").click_secondary();
    settle(&mut h);
    h.get_by_label("See-through").click();
    settle(&mut h);
    assert!(h.state().workspace.document().looks[&body].see_through);
    assert!(drawn_as_glass(&h));
    h.get_by_label("Body 1").click_secondary();
    settle(&mut h);
    h.get_by_label("Solid again").click();
    settle(&mut h);
    assert!(!h.state().workspace.document().looks[&body].see_through);
}

#[test]
fn a_thread_is_put_on_the_picked_round_face() {
    use shapeit_document::commands::Part;
    use shapeit_document::{Operation, StepId};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Thread);
    assert!(h.state().feature.is_none(), "no face: no card");
    // A rod ⌀8 × 5: short, the turns are slow to cut unoptimised.
    let workspace = &mut h.state_mut().workspace;
    let rod = shapeit_document::commands::command(
        workspace.document(),
        "model.cylinder",
        &serde_json::json!({ "radius": 4, "height": 5 }),
    )
    .unwrap();
    workspace.change("rod", |d| shapeit_document::commands::apply(d, rod));
    settle(&mut h);
    let body: StepId = *h.state().workspace.built.meshes.keys().next().unwrap();
    let smooth = h.state().workspace.built.mass[&body].volume;
    let mesh = &h.state().workspace.built.meshes[&body];
    let side = (0..mesh.faces.len())
        .find(|&k| !mesh.face_info(k).flat)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((body, Part::Face(side))), false);
    h.state_mut().run_command(&ctx, CommandId::Thread);
    settle(&mut h);
    let thread_of = |h: &Harness<'static, ShapeItApp>| match h
        .state()
        .workspace
        .document()
        .steps
        .last()
        .unwrap()
        .operation
    {
        Operation::Thread {
            diameter,
            pitch,
            real,
            ..
        } => (diameter, pitch, real),
        ref other => panic!("{other:?}"),
    };
    // The size is read from the face: ⌀8 is M8 × 1.25.
    assert_eq!(thread_of(&h), (8.0, 1.25, false));
    let noted = shapeit_document::threads::noted(
        h.state().workspace.document(),
        &h.state().workspace.built.bodies,
    );
    assert_eq!(noted.len(), 1);
    // The view marks what the rebuild found, not what it finds each frame.
    assert_eq!(h.state().workspace.built.threads, noted);
    // The size is written beside the end of the thread it names.
    let place = noted[0].place;
    let end = [0, 1, 2].map(|i| place.base[i] + place.axis[i] * place.length);
    let (rect, _) = h.state().viewport.last.clone().unwrap();
    let seen = h.state().viewport.camera.project(
        shapeit_render::glam::DVec3::from(end),
        f64::from(rect.width()),
        f64::from(rect.height()),
    );
    let at = seen.map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32));
    let at = at.unwrap();
    h.step();
    let written = h.output().shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "M8×1.25" => Some(t.pos),
        _ => None,
    });
    assert!(written.unwrap().distance(at) < 30.0, "{written:?} {at:?}");
    assert!(!noted[0].place.internal);
    assert!((h.state().workspace.built.mass[&body].volume - smooth).abs() < 1.0);

    h.get_by_label("Cut real turns").click();
    settle(&mut h);
    assert_eq!(thread_of(&h), (8.0, 1.25, true));
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    assert!(h.state().workspace.built.mass[&body].volume < smooth - 12.0);
}

#[test]
fn a_drawing_has_a_sheet_for_each_part() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::AddCylinder);
    h.state_mut().place(None);
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::Drawing);
    h.run_steps(4);
    h.get_by_label("A sheet for each part").click();
    h.run_steps(4);
    // The sheet of the model, then one for each of the two parts.
    h.get_by_label("Sheet 1 of 3");
    h.get_by_label("Next").click();
    h.run_steps(4);
    h.get_by_label("Sheet 2 of 3");

    let pdf = dir.path().join("set.pdf");
    h.state_mut().export_drawing(&pdf);
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(
        String::from_utf8_lossy(&bytes).contains("/Count 3"),
        "three pages"
    );
    let svg = dir.path().join("set.svg");
    h.state_mut().export_drawing(&svg);
    for n in 1..=3 {
        assert!(dir.path().join(format!("set-0{n}.svg")).exists(), "{n}");
    }
}

#[test]
fn a_list_on_a_part_card_opens_over_the_card_and_takes_a_click() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().insert_part("washer");
    settle(&mut h);
    let body = h.state().workspace.document().steps[0].id;
    let width = |h: &Harness<'static, ShapeItApp>| {
        let m = h.state().workspace.built.mass[&body];
        m.max[0] - m.min[0]
    };
    assert!((width(&h) - 16.0).abs() < 0.1, "{}", width(&h));
    // Real presses, a frame apart, as a mouse makes them.
    let tap = |h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2| {
        h.event(egui::Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
        settle(h);
    };
    let combo = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Size")
        .rect()
        .center();
    tap(&mut h, combo);
    // A small size: its row of the list lies over the card.
    let row = h.get_by_label("M3").rect().center();
    tap(&mut h, row);
    assert!((width(&h) - 7.0).abs() < 0.1, "{}", width(&h));
    // Again, with the card clicked last and so on top.
    let combo = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Size")
        .rect()
        .center();
    tap(&mut h, combo);
    let row = h.get_by_label("M2").rect().center();
    tap(&mut h, row);
    assert!((width(&h) - 5.0).abs() < 0.1, "{}", width(&h));
}

#[test]
fn several_bodies_are_patterned_at_once_and_undone_together() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().insert_part("washer");
    h.state_mut().feature = None;
    h.state_mut().insert_part("washer_spring");
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().feature = None;
    let bodies: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    h.state_mut().workspace.selection = bodies.to_vec();
    h.state_mut().run_command(&ctx, CommandId::Pattern);
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 4);
    for body in &bodies {
        assert!(h.state().workspace.built.mass.contains_key(body));
    }
    h.state_mut().run_command(&ctx, CommandId::Undo);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 2);
}

#[test]
fn several_bodies_are_moved_by_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    for part in ["washer", "washer_spring"] {
        h.state_mut().feature = None;
        h.state_mut().insert_part(part);
        settle(&mut h);
    }
    h.state_mut().feature = None;
    let bodies: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    h.state_mut().workspace.selection = bodies.to_vec();
    h.state_mut().run_command(&ctx, CommandId::MoveBody);
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 3);
    for body in &bodies {
        assert!(h.state().workspace.built.mass[body].min[0] > 0.0);
    }
}

#[test]
fn a_thread_can_be_put_on_every_hole_like_the_picked_one() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let workspace = &mut h.state_mut().workspace;
        let c = shapeit_document::commands::command(workspace.document(), name, &args).unwrap();
        workspace.change(name, |d| shapeit_document::commands::apply(d, c));
        settle(h);
    };
    run(
        &mut h,
        "model.box",
        serde_json::json!({ "size": [40, 20, 10] }),
    );
    let plate = h.state().workspace.document().steps[0].id;
    for x in [10, 30] {
        let args = serde_json::json!({ "body": format!("b{}", plate.0), "at": [x, 10, 10], "diameter": 5 });
        run(&mut h, "model.hole", args);
    }
    let mesh = h.state().workspace.built.meshes[&plate].clone();
    let wall = mesh
        .face_roots()
        .find(|&k| !mesh.face_info(k).flat)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((plate, Part::Face(wall))), false);
    h.state_mut().run_command(&ctx, CommandId::Thread);
    settle(&mut h);
    assert_eq!(h.state().feature.as_ref().unwrap().like.len(), 1);
    h.state_mut().feature.as_mut().unwrap().all_like = true;
    let before = h.state().workspace.document().steps.len();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), before + 1);
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?} {:?}",
        h.state().workspace.built.errors,
        h.state()
            .workspace
            .document()
            .steps
            .iter()
            .rev()
            .take(2)
            .map(|s| &s.operation)
            .collect::<Vec<_>>()
    );
    // Both have it now: neither is offered again beside the other.
    let mesh = h.state().workspace.built.meshes[&plate].clone();
    let wall = mesh
        .face_roots()
        .find(|&k| !mesh.face_info(k).flat)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((plate, Part::Face(wall))), false);
    h.state_mut().run_command(&ctx, CommandId::Thread);
    settle(&mut h);
    assert!(h.state().feature.as_ref().unwrap().like.is_empty());
}

#[test]
fn a_thread_mark_is_not_drawn_through_a_body_in_front_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let add = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change("add", |d| shapeit_document::commands::apply(d, c));
        settle(h);
    };
    let written = |h: &mut Harness<'static, ShapeItApp>| {
        // Once to see that the view rests, once to draw what was found.
        h.step();
        h.step();
        h.output()
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "M8×1.25"))
    };
    add(
        &mut h,
        "model.cylinder",
        serde_json::json!({"radius": 4, "height": 20}),
    );
    add(
        &mut h,
        "model.thread",
        serde_json::json!({"body": "b1", "face": [4, 0, 10], "diameter": 8, "pitch": 1.25}),
    );
    // Only on what is picked.
    assert!(!written(&mut h));
    let rod = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.select(Some(rod), false);
    assert!(written(&mut h));
    add(
        &mut h,
        "model.box",
        serde_json::json!({"size": [40, 40, 40], "at": [-20, -20, -10]}),
    );
    h.state_mut().workspace.select(Some(rod), false);
    assert!(!written(&mut h));
}

#[test]
fn the_view_keeps_its_place_when_a_sketch_opens_and_something_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [30, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let view = |h: &Harness<'static, ShapeItApp>| h.state().viewport.last.clone().unwrap().0;
    let before = view(&h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = vec![block];
    settle(&mut h);
    assert_eq!(view(&h), before);
    h.state_mut().workspace.selection.clear();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    assert!(h.state().sketch.is_some());
    assert_eq!(view(&h), before);
}

#[test]
fn a_fillet_size_from_a_larger_part_is_not_taken_to_a_small_one() {
    use shapeit_commands::CommandId;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    let body = h.state().workspace.document().steps[0].id;
    let offered = |h: &mut Harness<'static, ShapeItApp>, last: &str| {
        let ctx = ctx.clone();
        let app = h.state_mut();
        app.feature = None;
        app.settings
            .last
            .insert("cmd-chamfer".into(), last.to_owned());
        app.workspace.parts = vec![(body, shapeit_document::commands::Part::Edge(0))];
        app.run_command(&ctx, CommandId::Chamfer);
        settle(h);
        h.state().feature.as_ref().unwrap().distance.clone()
    };
    let large = offered(&mut h, "148");
    assert_ne!(large, "148");
    assert_eq!(offered(&mut h, "0.5"), "0.5");
}

#[test]
fn a_card_takes_the_keyboard_with_its_value_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [30, 30, 30]}),
    );
    let body = h.state().workspace.document().steps[0].id;
    let open = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut().workspace.parts = vec![(body, shapeit_document::commands::Part::Edge(0))];
        h.state_mut()
            .run_command(&ctx, shapeit_commands::CommandId::Chamfer);
        settle(h);
    };
    let press = |h: &mut Harness<'static, ShapeItApp>, key: egui::Key| {
        h.key_press(key);
        settle(h);
    };
    open(&mut h);
    // Typing replaces the value; Enter applies it.
    h.event(egui::Event::Text("3".to_owned()));
    settle(&mut h);
    assert_eq!(h.state().feature.as_ref().unwrap().distance, "3");
    press(&mut h, egui::Key::Enter);
    assert!(h.state().feature.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 2);
    // Escape still cancels from inside the field.
    open(&mut h);
    press(&mut h, egui::Key::Escape);
    assert!(h.state().feature.is_none());
    assert_eq!(h.state().workspace.document().steps.len(), 2);
}

#[test]
fn a_sketch_on_a_face_counts_from_the_model_zero() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    add_step(&mut h, "sketch.new", serde_json::json!({}));
    add_step(
        &mut h,
        "sketch.rectangle",
        serde_json::json!({"sketch": "s1", "corner": [100, 50], "opposite": [140, 80]}),
    );
    add_step(
        &mut h,
        "model.extrude",
        serde_json::json!({"sketch": "s1", "distance": 20}),
    );
    let body = h.state().workspace.document().steps[1].id;
    let top = {
        let mesh = &h.state().workspace.built.meshes[&body];
        mesh.face_roots()
            .find(|&k| mesh.face_info(k).normal[2] > 0.9)
            .unwrap()
    };
    h.state_mut().workspace.parts = vec![(body, shapeit_document::commands::Part::Face(top))];
    h.state_mut()
        .run_command(&ctx, shapeit_commands::CommandId::NewSketch);
    settle(&mut h);
    let sketch = h.state().sketch.as_ref().unwrap().step;
    let plane = h.state().workspace.sketch_of(sketch).unwrap().plane;
    let origin = plane.origin;
    assert!(
        origin[0].abs() < 1e-6 && origin[1].abs() < 1e-6 && (origin[2] - 20.0).abs() < 1e-6,
        "{origin:?}"
    );
}

#[test]
fn similar_edges_are_chosen_near_first_then_everywhere() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    add_step(&mut h, "sketch.new", serde_json::json!({}));
    add_step(
        &mut h,
        "sketch.rectangle",
        serde_json::json!({"sketch": "s1", "corner": [0, 0], "opposite": [100, 40]}),
    );
    for x in [20, 50, 80] {
        add_step(
            &mut h,
            "sketch.circle",
            serde_json::json!({"sketch": "s1", "center": [x, 20], "radius": 8}),
        );
    }
    add_step(
        &mut h,
        "model.extrude",
        serde_json::json!({"sketch": "s1", "distance": 10, "regions": [[2, 2]]}),
    );
    let body = h
        .state()
        .workspace
        .built
        .meshes
        .keys()
        .copied()
        .next()
        .unwrap();
    // The rim of one hole on the top face.
    let rim = {
        let mesh = &h.state().workspace.built.meshes[&body];
        mesh.edge_roots()
            .find(|&k| {
                mesh.edge_closed(k) && mesh.edge_line(k).iter().all(|p| (p[2] - 10.0).abs() < 0.1)
            })
            .unwrap()
    };
    h.state_mut().workspace.parts = vec![(body, Part::Edge(rim))];
    let grow = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut()
            .run_command(&ctx, shapeit_commands::CommandId::SelectSimilar);
        settle(h);
        h.state().workspace.parts.len()
    };
    // The three rims of the top face, then those of the bottom too.
    assert_eq!(grow(&mut h), 3);
    assert_eq!(grow(&mut h), 6);
    assert_eq!(grow(&mut h), 6);
}

#[test]
fn chosen_curves_are_arrayed_in_a_grid_and_mirrored() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(&mut h, "sketch.new", serde_json::json!({}));
    add_step(
        &mut h,
        "sketch.circle",
        serde_json::json!({"sketch": "s1", "center": [10, 10], "radius": 3}),
    );
    let sketch = h.state().workspace.document().steps[0].id;
    let circles = |h: &Harness<'static, ShapeItApp>| {
        h.state()
            .workspace
            .sketch_of(sketch)
            .unwrap()
            .curves
            .iter()
            .filter(|c| !c.construction)
            .count()
    };
    let first = h.state().workspace.sketch_of(sketch).unwrap().curves[0]
        .id
        .to_string();
    add_step(
        &mut h,
        "sketch.pattern",
        serde_json::json!({"sketch": "s1", "curves": [first], "count": 7,
            "step": [10, 0], "count2": 2, "step2": [0, 20]}),
    );
    assert_eq!(circles(&h), 14);
    add_step(
        &mut h,
        "sketch.mirror",
        serde_json::json!({"sketch": "s1", "curves": [first], "axis": "x"}),
    );
    assert_eq!(circles(&h), 15);
}

#[test]
fn the_array_menu_copies_the_chosen_circle() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(&mut h, "sketch.new", serde_json::json!({}));
    add_step(
        &mut h,
        "sketch.circle",
        serde_json::json!({"sketch": "s1", "center": [10, 10], "radius": 3}),
    );
    let sketch = h.state().workspace.document().steps[0].id;
    let first = h.state().workspace.sketch_of(sketch).unwrap().curves[0]
        .id
        .to_string();
    h.state_mut().edit_sketch(sketch);
    settle(&mut h);
    let extrude = h.state().tr.tr("cmd-extrude");
    let before = h.get_by_label(&extrude).rect();
    h.state_mut().sketch.as_mut().unwrap().selected = vec![first];
    settle(&mut h);
    // What the selection adds goes after the buttons that are always there.
    assert_eq!(h.get_by_label(&extrude).rect(), before);
    let (array, make) = {
        let tr = &h.state().tr;
        (tr.tr("sketch-array"), tr.tr("sketch-array-make"))
    };
    h.get_by_label(&array).click();
    settle(&mut h);
    h.get_by_label(&make).click();
    settle(&mut h);
    // Four in a row, as the menu comes.
    assert_eq!(
        h.state().workspace.sketch_of(sketch).unwrap().curves.len(),
        4
    );
}

#[test]
fn a_rebuild_says_which_step_it_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    // Nothing is behind when the model is built.
    assert!(h.state().workspace.computing().is_none());
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    assert!(h.state().workspace.computing().is_none());
}

#[test]
fn a_step_is_called_by_what_it_does_until_it_is_renamed() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(&mut h, "sketch.new", serde_json::json!({}));
    add_step(
        &mut h,
        "sketch.rectangle",
        serde_json::json!({"sketch": "s1", "corner": [0, 0], "opposite": [10, 10]}),
    );
    add_step(
        &mut h,
        "model.extrude",
        serde_json::json!({"sketch": "s1", "distance": 25}),
    );
    let step = h.state().workspace.document().steps[1].clone();
    let called = |h: &Harness<'static, ShapeItApp>| {
        let app = h.state();
        crate::timeline::title(&app.tr, app.workspace.document(), &step)
    };
    assert!(called(&h).ends_with(" 25"), "{}", called(&h));
    h.state_mut()
        .timeline_action(crate::timeline::TimelineAction::Rename(step.id));
    settle(&mut h);
    // The old name is chosen: typing replaces it.
    h.event(egui::Event::Text("Бобышка".to_owned()));
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(called(&h), "Бобышка");
    assert!(h.state().naming_step.is_none());
}

#[test]
fn a_copy_put_off_or_already_saved_is_not_offered_again() {
    use shapeit_document::autosave::{Autosave, orphans};
    let dir = tempfile::tempdir().unwrap();
    let autosaves = Paths::portable_in(dir.path()).data.join("autosave");
    let file = dir.path().join("part.shapeit");
    let empty = shapeit_document::Document::new();
    shapeit_document::file::save(&empty, &file).unwrap();
    // One copy says what the file says, one is work never saved.
    for original in [Some(file.as_path()), None] {
        let saver = Autosave::start(&autosaves).unwrap();
        saver.write(&empty, original, "part").unwrap();
        saver.abandon();
    }
    let mut h = harness(app_in(dir.path()));
    h.state_mut().find_orphans();
    settle(&mut h);
    assert_eq!(orphans(&autosaves).len(), 1);
    h.get_by_label("Later").click();
    settle(&mut h);
    // New work from another crash is offered by itself, without it.
    let saver = Autosave::start(&autosaves).unwrap();
    saver.write(&empty, None, "fresh").unwrap();
    saver.abandon();
    h.state_mut().find_orphans();
    settle(&mut h);
    assert!(h.query_by_label("fresh").is_some());
    assert!(h.query_by_label("part").is_none());
    h.get_by_label("Later").click();
    settle(&mut h);
    // The next start keeps quiet; the menu brings them back.
    h.state_mut().find_orphans();
    settle(&mut h);
    assert!(h.query_by_label("Recover unsaved work").is_none());
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, shapeit_commands::CommandId::Recover);
    settle(&mut h);
    assert!(h.query_by_label("Recover unsaved work").is_some());
}

#[test]
fn a_box_in_a_sketch_chooses_curves_and_a_small_circle_is_taken_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run_steps(40);
    let step = h.state().sketch.as_ref().unwrap().step;
    for (x, radius) in [(0.0, 8.0), (30.0, 8.0), (-30.0, 0.4)] {
        h.state_mut()
            .sketch_action(crate::sketch_mode::SketchAction::Run(
                "sketch.circle",
                serde_json::json!({"sketch": format!("s{}", step.0), "center": [x, 0], "radius": radius}),
            ));
    }
    h.key_press(egui::Key::S);
    h.run_steps(3);
    let drag = |h: &mut Harness<'static, ShapeItApp>, from: [f64; 2], to: [f64; 2]| {
        let (from, to) = (on_screen(h, from), on_screen(h, to));
        h.hover_at(from);
        h.run_steps(2);
        h.drag_at(from);
        h.run_steps(2);
        h.hover_at(from.lerp(to, 0.5));
        h.run_steps(2);
        h.hover_at(to);
        h.run_steps(2);
        h.drop_at(to);
        h.run_steps(3);
    };
    let chosen =
        |h: &Harness<'static, ShapeItApp>| h.state().sketch.as_ref().unwrap().selected.len();
    // Left to right: only what is wholly inside.
    drag(&mut h, [-10.0, 10.0], [27.0, -10.0]);
    assert_eq!(chosen(&h), 1);
    // Right to left: also what it touches.
    drag(&mut h, [44.0, -16.0], [-10.0, 16.0]);
    assert_eq!(chosen(&h), 2);

    // A circle too small to be told from its centre is taken as a circle.
    let circle = h.state().workspace.sketch_of(step).unwrap().curves[2]
        .id
        .to_string();
    let at = on_screen(&h, [-30.0, 0.0]);
    click_at(&mut h, at);
    assert_eq!(h.state().sketch.as_ref().unwrap().selected, [circle]);
}

#[test]
fn what_is_picked_stays_the_same_edge_after_the_body_is_rebuilt() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [30, 20, 10]}),
    );
    let body = h.state().workspace.document().steps[0].id;
    let line = |h: &Harness<'static, ShapeItApp>, k: usize| {
        h.state().workspace.built.meshes[&body].edge_line(k)
    };
    let roots: Vec<usize> = h.state().workspace.built.meshes[&body]
        .edge_roots()
        .collect();
    // One edge to be rounded away, and one far from it that stays.
    let gone = roots[0];
    let middle = |l: &[[f32; 3]]| {
        let (a, b) = (l[0], *l.last().unwrap());
        [0, 1, 2].map(|i| (a[i] + b[i]) / 2.0)
    };
    let from = middle(&line(&h, gone));
    let kept = *roots
        .iter()
        .max_by(|&&a, &&b| {
            let far = |k| {
                let m = middle(&line(&h, k));
                (0..3).map(|i| (m[i] - from[i]).powi(2)).sum::<f32>()
            };
            far(a).total_cmp(&far(b))
        })
        .unwrap();
    let was = middle(&line(&h, kept));
    h.state_mut().workspace.parts = vec![(body, Part::Edge(gone)), (body, Part::Edge(kept))];
    add_step(
        &mut h,
        "model.fillet",
        serde_json::json!({"body": "b1", "edges": [from], "radius": 2}),
    );
    let parts = h.state().workspace.parts.clone();
    assert_eq!(parts.len(), 1, "{parts:?}");
    let Part::Edge(k) = parts[0].1 else {
        panic!("{parts:?}");
    };
    let now = middle(&line(&h, k));
    assert!(
        (0..3).all(|i| (now[i] - was[i]).abs() < 0.01),
        "{was:?} {now:?}"
    );
    // Taken back, both edges are picked again.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::Undo);
    settle(&mut h);
    assert_eq!(
        h.state().workspace.parts,
        [(body, Part::Edge(gone)), (body, Part::Edge(kept))]
    );
}

#[test]
fn a_hole_of_12_is_offered_m14_and_only_holes_as_deep_are_like_it() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let workspace = &mut h.state_mut().workspace;
        let c = shapeit_document::commands::command(workspace.document(), name, &args).unwrap();
        workspace.change(name, |d| shapeit_document::commands::apply(d, c));
        settle(h);
    };
    run(
        &mut h,
        "model.box",
        serde_json::json!({ "size": [90, 30, 40] }),
    );
    let plate = h.state().workspace.document().steps[0].id;
    // Two holes right through and a blind one, all ⌀12.
    for (x, depth) in [(15, None), (45, None), (75, Some(20))] {
        let mut args = serde_json::json!({ "body": format!("b{}", plate.0), "at": [x, 15, 40], "diameter": 12 });
        if let Some(depth) = depth {
            args["depth"] = depth.into();
        }
        run(&mut h, "model.hole", args);
    }
    assert!(h.state().workspace.built.errors.is_empty());
    let mesh = h.state().workspace.built.meshes[&plate].clone();
    let through = mesh
        .face_roots()
        .find(|&k| {
            let measured = h.state().workspace.measure(plate, Part::Face(k));
            matches!(
                measured.map(|m| m.measure),
                Some(shapeit_core::measure::Measure::Face {
                    shape: shapeit_core::measure::FaceShape::Cylinder { height, .. },
                    ..
                }) if height > 30.0
            )
        })
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((plate, Part::Face(through))), false);
    h.state_mut().run_command(&ctx, CommandId::Thread);
    settle(&mut h);
    let card = h.state().feature.as_ref().unwrap();
    assert_eq!((card.distance.as_str(), card.pitch.as_str()), ("14", "2"));
    assert_eq!(card.like.len(), 1, "the blind hole is not like it");
    assert!(
        h.state().workspace.built.errors.is_empty(),
        "{:?}",
        h.state().workspace.built.errors
    );
}

#[test]
fn real_turns_from_the_card_keep_the_gap_asked_for() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let workspace = &mut h.state_mut().workspace;
    let args = serde_json::json!({ "radius": 4, "height": 5 });
    let c =
        shapeit_document::commands::command(workspace.document(), "model.cylinder", &args).unwrap();
    workspace.change("rod", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let rod = h.state().workspace.document().steps[0].id;
    let mesh = h.state().workspace.built.meshes[&rod].clone();
    let wall = mesh
        .face_roots()
        .find(|&k| !mesh.face_info(k).flat)
        .unwrap();
    h.state_mut()
        .workspace
        .pick_part(Some((rod, Part::Face(wall))), false);
    h.state_mut().run_command(&ctx, CommandId::Thread);
    settle(&mut h);
    let card = h.state_mut().feature.as_mut().unwrap();
    card.real = true;
    card.gap = "0,4".to_owned();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    assert!(h.state().workspace.built.errors.is_empty());
    let steps = &h.state().workspace.document().steps;
    assert!(matches!(
        steps.last().unwrap().operation,
        shapeit_document::Operation::Thread { real: true, gap, .. } if (gap - 0.4).abs() < 1e-9
    ));
    let mass = &h.state().workspace.built.mass[&rod];
    let across = mass.max[0] - mass.min[0];
    assert!((across - 7.6).abs() < 0.05, "{across}");
}

#[test]
fn several_round_faces_picked_are_offered_to_be_moved_and_threaded() {
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let workspace = &mut h.state_mut().workspace;
    for (name, args) in [
        ("model.box", serde_json::json!({ "size": [60, 30, 20] })),
        (
            "model.hole",
            serde_json::json!({ "body": "b1", "at": [15, 15, 20], "diameter": 12 }),
        ),
        (
            "model.hole",
            serde_json::json!({ "body": "b1", "at": [45, 15, 20], "diameter": 12 }),
        ),
    ] {
        let c = shapeit_document::commands::command(workspace.document(), name, &args).unwrap();
        workspace.change(name, |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    let face_at = |h: &Harness<'static, ShapeItApp>, at: [f64; 3]| {
        let body = &h.state().workspace.built.bodies[&block];
        body.face_near(at).unwrap().0
    };
    for (i, at) in [[21.0, 15.0, 10.0], [51.0, 15.0, 10.0]]
        .into_iter()
        .enumerate()
    {
        let wall = face_at(&h, at);
        h.state_mut()
            .workspace
            .pick_part(Some((block, Part::Face(wall))), i > 0);
    }
    h.run_steps(2);
    h.get_by_label("Offset faces");
    h.get_by_label("Thread").click();
    settle(&mut h);
    let card = h.state().feature.as_ref().unwrap();
    assert_eq!(card.like.len(), 1);
    assert!(card.all_like);
}

#[test]
fn a_thread_step_is_changed_in_all_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let workspace = &mut h.state_mut().workspace;
    for (name, args) in [
        ("model.box", serde_json::json!({ "size": [30, 30, 20] })),
        (
            "model.hole",
            serde_json::json!({ "body": "b1", "at": [15, 15, 20], "diameter": 10.2 }),
        ),
        (
            "model.thread",
            serde_json::json!({ "body": "b1", "face": [20.1, 15, 10], "diameter": 12, "pitch": 1.75 }),
        ),
    ] {
        let c = shapeit_document::commands::command(workspace.document(), name, &args).unwrap();
        workspace.change(name, |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    let step = h.state().workspace.document().steps.last().unwrap().id;
    h.state_mut().open_step(step);
    h.run_steps(2);
    h.get_by_label("Pitch");
    h.get_by_label("Length (0: whole)");
    h.get_by_label("From the other end").click();
    settle(&mut h);
    let edited = h.state().workspace.document().step(step).unwrap();
    assert!(matches!(
        edited.operation,
        shapeit_document::Operation::Thread {
            flip: true,
            real: false,
            length: None,
            ..
        }
    ));
}

#[test]
fn a_long_history_is_folded_and_a_saved_model_keeps_what_was_built() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let workspace = &mut h.state_mut().workspace;
    let mut add = |name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(workspace.document(), name, &args).unwrap();
        workspace.change(name, |d| shapeit_document::commands::apply(d, c));
    };
    add("model.box", serde_json::json!({ "size": [400, 30, 10] }));
    for i in 0..24 {
        let at = [10 + i * 16, 15, 10];
        add(
            "model.hole",
            serde_json::json!({ "body": "b1", "at": at, "diameter": 6 }),
        );
    }
    settle(&mut h);
    // Twenty steps are at hand, and the holes alike are one chip.
    h.get_by_label("Earlier: 5");
    h.get_by_label_contains("×20").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("×20").is_none());

    let path = dir.path().join("holes.shapeit");
    h.state_mut().workspace.save_to(&path).unwrap();
    assert!(shapeit_document::file::load_cache(&path).is_some());
    h.state_mut().workspace.open(&path).unwrap();
    settle(&mut h);
    assert!(h.state().workspace.built.errors.is_empty());
    assert_eq!(h.state().workspace.built.states.len(), 25);
}

#[test]
fn a_threaded_rod_is_placed_by_its_position_and_keeps_the_thread() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let workspace = &mut h.state_mut().workspace;
    let mut add = |name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(workspace.document(), name, &args).unwrap();
        workspace.change(name, |d| shapeit_document::commands::apply(d, c));
    };
    add(
        "model.cylinder",
        serde_json::json!({ "radius": 7, "height": 14 }),
    );
    add(
        "model.thread",
        serde_json::json!({ "body": "b1", "face": [7, 0, 7], "diameter": 14, "pitch": 2 }),
    );
    settle(&mut h);
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(Some(body), false);
    h.run_steps(3);

    // The third position field down is Z; X is the first.
    let at = h
        .get_all_by_label("Position X")
        .last()
        .unwrap()
        .rect()
        .center();
    click_at(&mut h, at);
    h.event(egui::Event::Text("-7".into()));
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    let state = h.state();
    assert!(state.workspace.built.errors.is_empty());
    let steps = &state.workspace.document().steps;
    assert!(matches!(
        steps.last().unwrap().operation,
        shapeit_document::Operation::Move {
            offset: [-7.0, 0.0, 0.0],
            ..
        }
    ));
}

#[test]
fn linked_copies_are_made_in_a_row_and_say_what_they_repeat() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.cylinder",
        &serde_json::json!({ "radius": 5, "height": 10 }),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("cylinder", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let first = *h.state().workspace.built.mass.keys().next().unwrap();
    h.state_mut().workspace.select(Some(first), false);
    h.state_mut().run_command(&ctx, CommandId::Copy);
    settle(&mut h);
    let card = h.state_mut().feature.as_mut().unwrap();
    assert!(card.linked);
    card.distance = "30".into();
    card.copies = "5".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let built = &h.state().workspace.built;
    assert_eq!(built.mass.len(), 6);
    assert_eq!(built.links.len(), 5);
    let mut across: Vec<f64> = built
        .mass
        .values()
        .map(|m| m.min[0] - built.mass[&first].min[0])
        .collect();
    across.sort_by(f64::total_cmp);
    for (k, x) in across.iter().enumerate() {
        assert!((x - 30.0 * k as f64).abs() < 0.5, "{across:?}");
    }
    let last = *built.links.keys().next_back().unwrap();
    h.state_mut().workspace.select(Some(first), false);
    h.run_steps(3);
    h.get_by_label_contains("5 linked copies");
    h.state_mut().workspace.select(Some(last), false);
    h.run_steps(3);
    h.get_by_label_contains("A linked copy of");
}

#[test]
fn a_picked_body_can_be_seen_alone_and_a_copy_lands_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    for (at, size) in [([0, 0, 0], [400, 10, 10]), ([0, 100, 0], [20, 20, 10])] {
        let c = shapeit_document::commands::command(
            h.state().workspace.document(),
            "model.box",
            &serde_json::json!({ "size": size, "at": at }),
        )
        .unwrap();
        h.state_mut()
            .workspace
            .change("box", |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    let long = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.select(Some(long), false);
    h.run_steps(3);
    // On the island and on the body's bar alike.
    h.get_all_by_label("Show only the selection")
        .next()
        .unwrap()
        .click();
    h.run_steps(3);
    assert!(h.state().workspace.isolation.is_some());
    // With nothing picked the way back is still there.
    h.state_mut().workspace.select(None, false);
    h.run_steps(3);
    h.get_all_by_label("Show only the selection")
        .next()
        .unwrap()
        .click();
    h.run_steps(3);
    assert!(h.state().workspace.isolation.is_none());

    // A long part is copied across, not end to end.
    h.state_mut().workspace.select(Some(long), false);
    h.state_mut().run_command(&ctx, CommandId::Copy);
    settle(&mut h);
    let card = h.state().feature.as_ref().unwrap();
    assert_eq!((card.world_axis, card.distance.as_str()), (1, "12"));
}

#[test]
fn a_body_is_fixed_after_asking_and_a_slow_one_is_offered() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    for (name, args) in [
        ("model.box", serde_json::json!({ "size": [40, 30, 10] })),
        (
            "model.hole",
            serde_json::json!({ "body": "b1", "at": [8, 8, 10], "diameter": 6 }),
        ),
    ] {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    let volume = h.state().workspace.built.mass[&block].volume;
    let path = dir.path().join("plate.shapeit");
    shapeit_document::file::save(h.state().workspace.document(), &path).unwrap();
    h.state_mut().workspace.path = Some(path.clone());

    h.state_mut().workspace.select(Some(block), false);
    h.state_mut().run_command(&ctx, CommandId::FixBody);
    h.run_steps(3);
    h.get_by_label_contains("steps go");
    h.get_by_label("Fix").click();
    h.run_steps(3);
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    assert!((h.state().workspace.built.mass[&block].volume - volume).abs() < 1e-3);
    let before = shapeit_document::file::load(&dir.path().join("plate.before-fix.shapeit"));
    assert_eq!(before.unwrap().steps.len(), 2);
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 2);

    // Slow enough, and the offer comes by itself, once.
    for state in &mut h.state_mut().workspace.built.states {
        state.time = std::time::Duration::from_secs(60);
    }
    h.state_mut().offer_to_fix();
    h.run_steps(3);
    h.get_by_label_contains("takes long to build");
    h.get_by_label("Not now").click();
    h.run_steps(3);
    h.state_mut().offer_to_fix();
    h.run_steps(3);
    assert!(h.query_by_label_contains("takes long to build").is_none());
}

#[test]
fn many_selected_parts_share_one_size_label() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({ "size": [10, 10, 10] }),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.select(Some(block), false);
    h.state_mut().workspace.parts = (0..12)
        .map(|e| (block, shapeit_document::commands::Part::Edge(e)))
        .collect();
    h.run_steps(3);
    // The panel says it, and the one label in the view.
    assert_eq!(h.query_all_by_label_contains("12 ×").count(), 2);
}

#[test]
fn the_handles_of_a_body_come_with_their_tool() {
    use crate::handles::{Grip, for_tool, of_selection};
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(Some(body), false);
    settle(&mut h);
    let all = of_selection(&h.state().workspace);
    // A body that is only picked has nothing over it.
    assert!(for_tool(all.clone(), None).is_empty());
    assert_eq!(for_tool(all.clone(), Some(CommandId::RotateBody)).len(), 3);
    let scale = for_tool(all.clone(), Some(CommandId::Scale));
    assert!(matches!(scale[..], [ref one] if matches!(one.grip, Grip::Scale { .. })));
    // Its grip starts at the middle, as the arrows do.
    assert_eq!(scale[0].origin, all[0].origin);
    h.state_mut().run_command(&ctx, CommandId::MoveBody);
    settle(&mut h);
    assert_eq!(
        h.state().viewport.body_tool,
        Some((CommandId::MoveBody, body))
    );
    // Letting the body go puts the tool down.
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Cancel);
    h.state_mut().workspace.select(None, false);
    h.run_steps(3);
    assert_eq!(h.state().viewport.body_tool, None);
}

#[test]
fn a_smooth_curve_and_an_ellipse_are_drawn_by_clicks() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run_steps(40);
    let step = h.state().sketch.as_ref().unwrap().step;
    let click = |h: &mut Harness<'static, ShapeItApp>, to: [f64; 2]| {
        let at = on_screen(h, to);
        click_at(h, at);
        // Apart in time, so that two clicks are not taken as a double one.
        h.run_steps(40);
        settle(h);
    };
    let curves = |h: &Harness<'static, ShapeItApp>| {
        h.state().workspace.sketch_of(step).unwrap().curves.clone()
    };
    h.key_press(egui::Key::B);
    h.run_steps(3);
    for point in [[-30.0, 0.0], [-10.0, 20.0], [10.0, -10.0], [30.0, 10.0]] {
        click(&mut h, point);
    }
    assert!(curves(&h).is_empty(), "the curve goes on until it is ended");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    settle(&mut h);
    let made = curves(&h);
    assert!(matches!(
        &made[..],
        [c] if matches!(
            &c.geometry,
            shapeit_sketch::Geometry::Spline { points, closed: false, .. } if points.len() == 4
        )
    ));
    h.key_press(egui::Key::I);
    h.run_steps(3);
    for point in [[0.0, -30.0], [20.0, -30.0], [0.0, -22.0]] {
        click(&mut h, point);
    }
    let made = curves(&h);
    assert_eq!(made.len(), 2);
    assert!(matches!(
        made[1].geometry,
        shapeit_sketch::Geometry::Ellipse { minor, .. } if (minor - 8.0).abs() < 1.0
    ));
}

#[test]
fn a_smooth_curve_takes_typed_points_and_closes_on_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run_steps(40);
    let step = h.state().sketch.as_ref().unwrap().step;
    h.key_press(egui::Key::B);
    h.run_steps(3);
    for point in ["0;0", "20;10", "10;30", "-10;15", "0;0"] {
        h.event(egui::Event::Text(point.into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        settle(&mut h);
    }
    let curves = h.state().workspace.sketch_of(step).unwrap().curves.clone();
    assert!(matches!(
        &curves[..],
        [c] if matches!(
            &c.geometry,
            shapeit_sketch::Geometry::Spline { points, closed: true, .. } if points.len() == 4
        )
    ));
}

#[test]
fn a_tube_is_made_along_a_smooth_curve_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run_steps(40);
    h.key_press(egui::Key::B);
    h.run_steps(3);
    for point in ["0;0", "60;30", "120;-10", "180;20"] {
        h.event(egui::Event::Text(point.into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        settle(&mut h);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    settle(&mut h);
    h.get_by_label("Tube").click();
    h.run_steps(5);
    settle(&mut h);
    let card = h.state().feature.as_ref().unwrap();
    assert_eq!(card.kind, crate::feature_card::Kind::Tube);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    assert!(h.state().workspace.built.errors.is_empty());
    let mass = h.state().workspace.built.mass.values().next().unwrap();
    // 20 mm across with 2 mm walls, something over 180 mm long.
    let ring = std::f64::consts::PI * (100.0 - 64.0);
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    assert!(h.state().object_name(body).starts_with("Tube "));
    assert!(mass.volume > ring * 180.0 && mass.volume < ring * 260.0);
}

#[test]
fn copies_are_laid_along_a_curve_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    for (name, args) in [
        (
            "model.box",
            serde_json::json!({ "size": [8, 5, 2], "at": [-4, -2.5, -1] }),
        ),
        ("sketch.new", serde_json::json!({ "plane": "xy" })),
        (
            "sketch.spline",
            serde_json::json!({ "sketch": "s2", "points": [[0, 0], [60, 20], [120, 0]] }),
        ),
    ] {
        let command =
            shapeit_document::commands::command(h.state().workspace.document(), name, &args)
                .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, command));
        settle(&mut h);
    }
    let body = shapeit_document::StepId(1);
    h.state_mut().workspace.select(Some(body), false);
    h.state_mut().run_command(&ctx, CommandId::Pattern);
    h.run_steps(3);
    h.get_by_label("Along a curve").click();
    h.run_steps(5);
    settle(&mut h);
    let card = h.state_mut().feature.as_mut().unwrap();
    assert!(card.along.is_some());
    // The curve drawn in the view chooses itself by a click.
    card.along = Some(shapeit_document::StepId(99));
    h.run_steps(3);
    let (_, line, _) = h.state().viewport.path_picks[0].clone();
    let third = line[line.len() / 3];
    let (rect, _) = h.state().viewport.last.clone().unwrap();
    let seen = h
        .state()
        .viewport
        .camera
        .project(
            shapeit_render::glam::DVec3::from_array(third),
            f64::from(rect.width()),
            f64::from(rect.height()),
        )
        .unwrap();
    let at = rect.center() + egui::vec2(seen.x as f32, seen.y as f32);
    click_at(&mut h, at);
    h.run_steps(3);
    settle(&mut h);
    let card = h.state_mut().feature.as_mut().unwrap();
    assert_eq!(card.along, Some(shapeit_document::StepId(2)));
    card.count = "10".into();
    card.head_size = "90".into();
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    assert!(h.state().workspace.built.errors.is_empty());
    let mass = h.state().workspace.built.mass.values().next().unwrap();
    assert!((mass.volume - 800.0).abs() < 1.0, "{}", mass.volume);
}

/// A slow frame brings several typed values at once: each Enter takes its
/// own, none runs into the next.
#[test]
fn values_typed_within_one_frame_stay_apart() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    let step = h.state().sketch.as_ref().unwrap().step;
    h.key_press(egui::Key::C);
    h.run_steps(2);
    for text in ["70;20", "18", "70;-20", "18"] {
        let events = &mut h.input_mut().events;
        events.push(egui::Event::Text(text.to_owned()));
        events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(3);
    settle(&mut h);
    let sketch = h.state().workspace.sketch_of(step).unwrap();
    assert_eq!(sketch.curves.len(), 2);
}

/// A thread too wide for its hole says what would fit.
#[test]
fn a_thread_that_does_not_fit_says_what_the_hole_should_be() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let mut card = crate::feature_card::FeatureCard::new(
        crate::feature_card::Kind::Thread {
            body: shapeit_document::StepId(1),
            face: [0.0; 3],
        },
        shapeit_document::StepId(1),
        Vec::new(),
        None,
    );
    card.round = Some((14.0, true));
    card.set_thread((14.0, 1.25));
    h.state_mut().feature = Some(card);
    h.run_steps(3);
    let text = h.state().tr.tr_args(
        "feature-thread-hole-size",
        &[("now", "14"), ("need", "12.75"), ("unit", "mm")],
    );
    let _ = h.get_by_label(&text);
}

/// A linked copy follows the pattern of its original, so picking both gives
/// one pattern, not two on top of each other.
#[test]
fn a_pattern_of_a_body_and_its_linked_copy_is_made_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.cylinder",
        &serde_json::json!({ "radius": 5, "height": 10 }),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("cylinder", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let first = *h.state().workspace.built.mass.keys().next().unwrap();
    h.state_mut().workspace.select(Some(first), false);
    h.state_mut().run_command(&ctx, CommandId::Copy);
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let copy = *h.state().workspace.built.links.keys().next().unwrap();
    h.state_mut().workspace.select(Some(first), false);
    h.state_mut().workspace.select(Some(copy), true);
    h.state_mut().start_copies(true);
    let card = h.state().feature.as_ref().unwrap();
    assert!(card.also.is_empty());
}

/// A list of coordinates pasted into a sketch draws each shape of it.
#[test]
fn values_pasted_into_a_sketch_are_taken_one_to_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    let step = h.state().sketch.as_ref().unwrap().step;
    h.key_press(egui::Key::C);
    h.run_steps(2);
    h.event(egui::Event::Paste("0;0\r\n5\r\n30;0\r\n5\r\n".to_owned()));
    h.run_steps(3);
    settle(&mut h);
    let sketch = h.state().workspace.sketch_of(step).unwrap();
    assert_eq!(sketch.curves.len(), 2);
}

/// A pasted outline closes on itself, though it all comes in one frame.
#[test]
fn a_pasted_outline_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    let step = h.state().sketch.as_ref().unwrap().step;
    h.key_press(egui::Key::L);
    h.run_steps(2);
    h.event(egui::Event::Paste(
        "0;0\n20;0\n20;10\n0;10\n0;0\n".to_owned(),
    ));
    h.run_steps(12);
    settle(&mut h);
    let sketch = h.state().workspace.sketch_of(step).unwrap();
    assert_eq!(sketch.curves.len(), 4);
    assert_eq!(shapeit_sketch::regions::regions(&sketch).len(), 1);
}

/// A long name is cut in the list; the view beside it stays where it was.
#[test]
fn a_long_name_does_not_move_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.cylinder",
        &serde_json::json!({ "radius": 5, "height": 10 }),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let view = |h: &Harness<'static, ShapeItApp>| h.state().viewport.last.clone().unwrap().0;
    let before = view(&h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.change("name", |d| {
        d.look_mut(block).name = "Тарелки клапанных пружин выпускных ".repeat(4);
    });
    settle(&mut h);
    h.run_steps(3);
    assert_eq!(view(&h), before);
}

/// Shift in the list takes the run between two rows, as any list does.
#[test]
fn shift_takes_a_run_of_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    for _ in 0..10 {
        let c = shapeit_document::commands::command(
            h.state().workspace.document(),
            "model.box",
            &serde_json::json!({ "size": [10, 10, 10] }),
        )
        .unwrap();
        h.state_mut()
            .workspace
            .change("box", |d| shapeit_document::commands::apply(d, c));
    }
    settle(&mut h);
    let ids: Vec<_> = h
        .state()
        .workspace
        .document()
        .steps
        .iter()
        .map(|s| s.id)
        .collect();
    for (at, id) in ids.iter().enumerate() {
        h.state_mut()
            .workspace
            .change("name", |d| d.look_mut(*id).name = format!("Part {at}"));
    }
    settle(&mut h);
    h.get_by_label("Part 0").click();
    h.run_steps(2);
    h.get_by_label("Part 9")
        .click_modifiers(egui::Modifiers::SHIFT);
    h.run_steps(2);
    assert_eq!(h.state().workspace.selection, ids);
    // One label for them all, not one each.
    assert!(h.query_by_label_contains("10 ×").is_some());
}

#[test]
fn several_bodies_are_moved_turned_and_mirrored_together() {
    use crate::feature_card::CardAction;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    for id in [CommandId::AddBox, CommandId::AddCylinder] {
        h.state_mut().run_command(&ctx, id);
        h.state_mut().place(None);
        settle(&mut h);
    }
    let ids: Vec<_> = h.state().workspace.built.meshes.keys().copied().collect();
    h.state_mut().workspace.selection = ids.clone();
    let offered = h.state().context_commands();
    for id in [
        CommandId::MoveBody,
        CommandId::RotateBody,
        CommandId::Mirror,
    ] {
        assert!(offered.contains(&id), "{id:?} is not offered");
    }
    let mins = |h: &Harness<'static, ShapeItApp>| -> Vec<[f64; 3]> {
        let mass = &h.state().workspace.built.mass;
        ids.iter().map(|id| mass[id].min).collect()
    };
    let run = |h: &mut Harness<'static, ShapeItApp>,
               command: CommandId,
               set: &dyn Fn(&mut crate::feature_card::FeatureCard)| {
        h.state_mut().workspace.selection = ids.clone();
        h.state_mut().run_command(&ctx, command);
        set(h.state_mut().feature.as_mut().unwrap());
        h.state_mut().feature_action(CardAction::Changed);
        h.state_mut().feature_action(CardAction::Apply);
        settle(h);
    };

    let before = mins(&h);
    run(&mut h, CommandId::MoveBody, &|card| {
        card.world_axis = 2;
        card.distance = "50".into();
    });
    for (was, now) in before.iter().zip(mins(&h)) {
        assert!((now[2] - was[2] - 50.0).abs() < 1e-6, "{was:?} {now:?}");
    }

    // Half a turn about the middle of them both swaps their places over.
    let before = mins(&h);
    run(&mut h, CommandId::RotateBody, &|card| {
        card.degrees = "180".into();
    });
    let steps = &h.state().workspace.document().steps;
    let turned = match &steps.last().unwrap().operation {
        shapeit_document::Operation::Rotate { bodies, .. } => bodies.len(),
        other => panic!("{other:?}"),
    };
    assert_eq!(turned, 2);
    assert!(
        before
            .iter()
            .zip(mins(&h))
            .all(|(was, now)| (now[0] - was[0]).abs() > 1.0),
        "{before:?} {:?}",
        mins(&h)
    );

    run(&mut h, CommandId::Mirror, &|card| {
        card.world_axis = 2;
        card.separate = true;
    });
    assert_eq!(h.state().workspace.built.meshes.len(), 4);
}

#[test]
fn the_finder_puts_a_library_part() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::FindCommand);
    h.run();
    // The name of the set screw, as a user types it.
    let name = h.state().tr.tr("part-screw-set");
    h.event(egui::Event::Text(name.clone()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    let card = h.state().parts.card.as_ref().unwrap();
    assert_eq!(card.generator.id, "screw_set");
}

#[test]
fn several_bodies_are_copied_together() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    for id in [CommandId::AddBox, CommandId::AddCylinder] {
        h.state_mut().run_command(&ctx, id);
        h.state_mut().place(None);
        settle(&mut h);
    }
    let ids: Vec<_> = h.state().workspace.built.meshes.keys().copied().collect();
    assert_eq!(ids.len(), 2);
    h.state_mut().workspace.selection = ids.clone();
    // The bar by the selection offers it.
    assert!(h.state().context_commands().contains(&CommandId::Copy));
    h.state_mut().run_command(&ctx, CommandId::Copy);
    {
        let card = h.state_mut().feature.as_mut().unwrap();
        card.world_axis = 0;
        card.distance = "100".into();
        card.copies = "3".into();
    }
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Changed);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let built = &h.state().workspace.built;
    assert_eq!(built.meshes.len(), 8);
    for id in &ids {
        let start = built.mass[id].min[0];
        for k in 1..=3 {
            let at = start + 100.0 * f64::from(k);
            assert!(
                built.mass.values().any(|m| (m.min[0] - at).abs() < 1e-6),
                "no copy of {id:?} at {at}"
            );
        }
    }
    // Each goes by the name of its original, numbered on.
    let originals: Vec<String> = ids.iter().map(|id| h.state().object_name(*id)).collect();
    let copies: Vec<String> = h
        .state()
        .workspace
        .built
        .meshes
        .keys()
        .filter(|id| !ids.contains(id))
        .map(|id| h.state().object_name(*id))
        .collect();
    for original in &originals {
        for number in 2..=4 {
            let want = format!("{original} ({number})");
            assert!(copies.contains(&want), "no {want} in {copies:?}");
        }
    }
    // The whole of it is one change to undo.
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 2);
}

#[test]
fn turning_the_view_does_not_make_the_meshes_anew() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.state_mut().place(None);
    settle(&mut h);
    let made = |h: &Harness<'_, ShapeItApp>| {
        let canvas = &h.state().viewport.canvas;
        (canvas.shows, canvas.builds)
    };
    h.run_steps(1);
    let first = made(&h);
    h.state_mut().viewport.camera.orbit([40.0, 10.0].into());
    h.run_steps(1);
    assert_eq!(made(&h), first);
    // A pick repaints the body; its vertices are not made again.
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(None, false);
    h.run_steps(1);
    let plain = h.state().viewport.canvas.paints.clone();
    let shown = made(&h);
    h.state_mut().workspace.select(Some(body), false);
    h.run_steps(1);
    assert_ne!(made(&h).0, shown.0);
    assert_eq!(made(&h).1, shown.1);
    assert_ne!(h.state().viewport.canvas.paints, plain);
    // A change of shape makes them anew, once.
    h.state_mut().run_command(&ctx, CommandId::AddCylinder);
    h.state_mut().place(None);
    settle(&mut h);
    h.run_steps(1);
    assert_eq!(made(&h).1, shown.1 + 1);
}

/// Unites `b` into `a` as the user does from the menu.
fn unite(
    h: &mut Harness<'static, ShapeItApp>,
    a: shapeit_document::StepId,
    b: shapeit_document::StepId,
) {
    let ctx = h.ctx.clone();
    h.state_mut().workspace.select(Some(a), false);
    h.state_mut().workspace.select(Some(b), true);
    h.state_mut().run_command(&ctx, CommandId::Union);
    // With nothing to ask, the union goes straight on to a second rebuild.
    for _ in 0..3 {
        h.state_mut().workspace.wait(&ctx);
        h.run_steps(3);
    }
}

#[test]
fn a_union_offers_to_give_up_the_history_of_what_was_joined() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let run = |h: &mut Harness<'_, ShapeItApp>, name: &str, args: serde_json::Value| {
        h.state_mut().workspace.change(name, |d| {
            let c = shapeit_document::commands::command(d, name, &args).unwrap();
            shapeit_document::commands::apply(d, c)
        })
    };
    let a = run(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 10, 10]}),
    );
    let b = run(&mut h, "model.box", serde_json::json!({"size": [4, 4, 14]}));
    settle(&mut h);
    unite(&mut h, a, b);
    assert_eq!(h.state().workspace.document().steps.len(), 3);
    // Asked, and kept: the steps stay.
    h.get_by_label("Keep").click();
    h.run_steps(3);
    assert_eq!(h.state().workspace.document().steps.len(), 3);
    h.state_mut().workspace.undo();
    settle(&mut h);

    // Removed, and not to be asked again: one step holds the body.
    unite(&mut h, a, b);
    h.get_by_label_contains("Do not ask again").click();
    h.run_steps(2);
    h.get_by_label("Remove history").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 1);
    assert_eq!(h.state().settings.union_history, "remove");
    // Undo still brings it back while the program is open.
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), 3);
    h.state_mut().workspace.undo();
    settle(&mut h);
    unite(&mut h, a, b);
    settle(&mut h);
    assert!(h.query_by_label("Keep").is_none(), "no more questions");
    assert_eq!(h.state().workspace.document().steps.len(), 1);
}

#[test]
fn a_slow_frame_is_written_to_the_log_with_what_was_being_done() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().settings.show_frames = true;
    // The first look only learns what there is.
    h.state_mut().note_doing(&ctx);
    h.state_mut().note_doing(&ctx);
    h.state_mut().note_frame(1.0, 0.004);
    h.state_mut().note_frame(1.1, 0.050);
    // The same again soon after is not written twice.
    h.state_mut().note_frame(1.2, 0.055);
    h.run_steps(2);
    let log =
        std::fs::read_to_string(dir.path().join("logs/diagnostic.log")).unwrap_or_else(|_| {
            let data = h.state().paths.as_ref().map(|p| p.data.clone()).unwrap();
            std::fs::read_to_string(data.join("logs/diagnostic.log")).unwrap()
        });
    assert_eq!(log.matches("slow frame").count(), 1, "{log}");
    assert!(log.contains("slow frame 50 ms: view, still"), "{log}");
}

#[test]
fn the_search_button_opens_the_finder_for_a_real_click() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.run_steps(3);
    let name = h.state().tr.tr("top-search");
    let at = h.get_by_label(&name).rect().center();
    click_at(&mut h, at);
    assert!(h.state().scripts.find.is_some(), "it stays open");
    // A click elsewhere still closes it.
    click_at(&mut h, egui::pos2(40.0, 400.0));
    assert!(h.state().scripts.find.is_none());
}

#[test]
fn an_island_is_carried_to_another_side_and_stays_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    h.run_steps(5);
    let name = h.state().tr.tr("island-move");
    let filter = crate::islands::rect_id(crate::islands::Isle::Filter);
    let island: egui::Rect = h.ctx.data(|d| d.get_temp(filter)).unwrap();
    // The filter's own grip.
    let grip = h
        .query_all_by_label(&name)
        .map(|n| n.rect().center())
        .find(|p| island.contains(*p))
        .unwrap();
    let view = h.state().viewport.last.as_ref().unwrap().0;
    let to = egui::pos2(view.left() + 8.0, view.center().y);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(grip));
    h.run_steps(1);
    h.event(button(grip, true));
    h.run_steps(1);
    for at in [grip + egui::vec2(0.0, -40.0), view.center(), to] {
        h.event(egui::Event::PointerMoved(at));
        h.run_steps(1);
    }
    h.event(button(to, false));
    h.run_steps(5);
    let place = h.state().settings.islands.get("filter").cloned().unwrap();
    assert_eq!((place.side.as_str(), place.at), ("left", 500));
    // It stands upright by the left edge now.
    let island: egui::Rect = h.ctx.data(|d| d.get_temp(filter)).unwrap();
    assert!(island.height() > island.width() * 3.0, "{island:?}");
    assert!(
        (island.left() - view.left() - 12.0).abs() < 2.0,
        "{island:?}"
    );
    assert!(
        (island.center().y - view.center().y).abs() < 2.0,
        "{island:?}"
    );
    // And comes back where it was put.
    let file = Paths::portable_in(dir.path()).settings_file();
    let kept = std::fs::read_to_string(file).unwrap();
    assert!(kept.contains("islands") && kept.contains("left"), "{kept}");
}

#[test]
fn the_finder_list_stays_where_the_wheel_put_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.state_mut().open_finder();
    h.run_steps(3);
    // A row near the top whose name is nowhere else in the window.
    let list = crate::scripts_ui::found(&h.state().tr, &[], "");
    let first = list
        .iter()
        .take(9)
        .map(|f| f.0.clone())
        .find(|name| h.query_all_by_label(name).count() == 1)
        .unwrap();
    let start = h.get_by_label(&first).rect();
    h.event(egui::Event::PointerMoved(start.center()));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -6.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(30);
    let rolled = h.get_by_label(&first).rect();
    assert!(rolled.top() < start.top() - 60.0, "{start:?} {rolled:?}");
    // The arrows bring the chosen row back into sight.
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(30);
    assert!(h.get_by_label(&first).rect().top() > rolled.top());
}

#[test]
fn the_thread_tool_waits_for_a_round_face_to_be_clicked() {
    use shapeit_core::measure::{FaceShape, Measure};
    use shapeit_document::commands::Part;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.cylinder",
        serde_json::json!({"radius": 4, "height": 20}),
    );
    let body = h.state().workspace.document().steps[0].id;
    let (flat, round) = {
        let w = &h.state().workspace;
        let of = |want: bool| {
            w.built.meshes[&body]
                .face_roots()
                .into_iter()
                .find(|&k| {
                    let shape = w.measure(body, Part::Face(k)).map(|m| m.measure);
                    want == matches!(
                        shape,
                        Some(Measure::Face {
                            shape: FaceShape::Cylinder { .. },
                            ..
                        })
                    )
                })
                .unwrap()
        };
        (of(false), of(true))
    };
    let ctx = h.ctx.clone();
    let thread = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut().run_command(&ctx, CommandId::Thread);
        settle(h);
    };
    let filter = h.state().workspace.filter;
    thread(&mut h);
    assert!(h.state().thread_waits.is_some());
    assert_eq!(h.state().workspace.filter, crate::picking::Filter::Faces);
    // Escape gives the tool up and the filter back.
    h.state_mut().run_command(&ctx, CommandId::Cancel);
    settle(&mut h);
    assert!(h.state().thread_waits.is_none());
    assert_eq!(h.state().workspace.filter, filter);
    thread(&mut h);
    h.state_mut().pick(Some((body, Part::Face(flat))), false);
    settle(&mut h);
    assert!(h.state().thread_waits.is_some() && h.state().feature.is_none());
    h.state_mut().pick(Some((body, Part::Face(round))), false);
    settle(&mut h);
    assert!(h.state().thread_waits.is_none());
    assert_eq!(h.state().workspace.filter, filter);
    assert!(h.state().feature.is_some(), "the thread card is open");
}

#[test]
fn a_hidden_body_picked_in_the_list_has_no_size_over_the_view() {
    fn volumes(shape: &egui::Shape) -> usize {
        match shape {
            egui::Shape::Vec(all) => all.iter().map(volumes).sum(),
            egui::Shape::Text(text) => usize::from(text.galley.text().contains("V ")),
            _ => 0,
        }
    }
    let written = |h: &Harness<'static, ShapeItApp>| -> usize {
        h.output().shapes.iter().map(|c| volumes(&c.shape)).sum()
    };
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    add_step(
        &mut h,
        "model.box",
        serde_json::json!({"size": [10, 20, 30]}),
    );
    let body = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = vec![body];
    settle(&mut h);
    let shown = written(&h);
    h.state_mut().workspace.editor.look_mut(body).hidden = true;
    settle(&mut h);
    // The properties keep the size; the view no longer writes it.
    assert_eq!(written(&h), shown - 1);
}

#[test]
fn a_save_is_written_behind_the_window_and_keeps_later_changes_unsaved() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let add_box = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut().run_command(&ctx, CommandId::AddBox);
        h.state_mut().place(None);
        settle(h);
    };
    add_box(&mut h);
    let path = dir.path().join("part.shapeit");
    h.state_mut().workspace.save_behind(&path).unwrap();
    // Changed while it is being written.
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.state_mut().place(None);
    h.state_mut().workspace.finish_saving();
    assert!(h.state().workspace.editor.is_dirty());
    assert_eq!(h.state().workspace.path.as_deref(), Some(path.as_path()));
    assert_eq!(shapeit_document::file::load(&path).unwrap().steps.len(), 1);

    // The Save command writes the second box and clears the mark.
    settle(&mut h);
    h.state_mut().run_command(&ctx, CommandId::Save);
    settle(&mut h);
    assert!(!h.state().workspace.editor.is_dirty());
    assert_eq!(shapeit_document::file::load(&path).unwrap().steps.len(), 2);
    assert!(h.state_mut().workspace.take_save_error().is_none());
}

#[test]
fn a_double_click_on_a_sketch_opens_it_without_renaming() {
    let dir = tempfile::tempdir().unwrap();
    // Short frames: two clicks then fall within a double click.
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_step_dt(0.02)
        .build_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app_in(dir.path()));
    h.ctx
        .set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Tofu);
    settle(&mut h);
    add_step(&mut h, "sketch.new", serde_json::json!({"plane": "xy"}));
    let sketch = h.state().workspace.document().steps[0].id;
    let name = h.state().object_name(sketch);
    let at = h.get_by_label(&name).rect().center();
    h.event(egui::Event::PointerMoved(at));
    h.step();
    // Two clicks a frame apart: egui counts them as a double click.
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
        }
        h.step();
    }
    h.step();
    let field = h.state().tr.tr("body-rename");
    assert_eq!(h.state().sketch.as_ref().map(|s| s.step), Some(sketch));
    assert!(h.query_by_label(&field).is_none());
}

#[test]
fn w_e_and_r_take_the_handles_of_a_body_and_put_them_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [20, 20, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.select(Some(block), false);
    settle(&mut h);
    let steps = h.state().workspace.document().steps.len();
    for (key, id) in [
        (egui::Key::W, CommandId::MoveBody),
        (egui::Key::E, CommandId::RotateBody),
        (egui::Key::R, CommandId::Scale),
    ] {
        h.key_press(key);
        settle(&mut h);
        assert_eq!(h.state().viewport.body_tool, Some((id, block)), "{key:?}");
        // Nothing is changed and no card is opened by the key alone.
        assert!(h.state().feature.is_none(), "{key:?}");
    }
    h.key_press(egui::Key::R);
    settle(&mut h);
    assert_eq!(h.state().viewport.body_tool, None);
    assert_eq!(h.state().workspace.document().steps.len(), steps);

    // A face picked is enough: all of the manipulator, or one by its key.
    let grips = |h: &Harness<'static, ShapeItApp>| {
        let shown = crate::handles::shown(&h.state().workspace, true, None);
        use crate::handles::Grip;
        [
            shown.iter().any(|g| matches!(g.grip, Grip::Move { .. })),
            shown.iter().any(|g| matches!(g.grip, Grip::Rotate { .. })),
            shown.iter().any(|g| matches!(g.grip, Grip::Scale { .. })),
        ]
    };
    use shapeit_document::commands::Part;
    for part in [Part::Face(0), Part::Edge(0), Part::Vertex(0)] {
        h.state_mut().workspace.pick_many(&[(block, part)], false);
        settle(&mut h);
        assert_eq!(grips(&h), [true; 3], "{part:?}");
        h.key_press(egui::Key::W);
        settle(&mut h);
        assert_eq!(
            h.state().viewport.body_tool,
            Some((CommandId::MoveBody, block)),
            "{part:?}"
        );
        h.key_press(egui::Key::W);
        settle(&mut h);
        assert_eq!(h.state().viewport.body_tool, None);
    }
    // The button by the cube hides it, and a key brings it back.
    h.state_mut().viewport_action(
        &egui::Context::default(),
        ViewportAction::Command(shapeit_commands::CommandId::ViewManipulator),
    );
    settle(&mut h);
    assert!(!h.state().settings.manipulator);
    h.key_press(egui::Key::W);
    settle(&mut h);
    assert!(h.state().settings.manipulator);
    assert!(h.state().feature.is_none());
}

#[test]
fn the_manipulator_of_a_picked_edge_moves_turns_and_scales_by_the_mouse() {
    use crate::handles::Grip;
    use crate::picking::View;
    use shapeit_document::commands::Part;
    use shapeit_render::glam::DVec3;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [20, 20, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    h.state_mut()
        .workspace
        .pick_part(Some((block, Part::Edge(0))), false);
    settle(&mut h);

    type Wanted = fn(&Grip) -> bool;
    let grips: [Wanted; 3] = [
        |g| matches!(g, Grip::Move { axis: 0, .. }),
        |g| matches!(g, Grip::Rotate { axis: 2, .. }),
        |g| matches!(g, Grip::Scale { .. }),
    ];
    for wanted in grips {
        let steps = h.state().workspace.document().steps.len();
        let handle = crate::handles::shown(&h.state().workspace, true, None)
            .into_iter()
            .find(|g| wanted(&g.grip))
            .unwrap();
        let rect = h.state().viewport.last.as_ref().unwrap().0;
        let camera = h.state().viewport.camera;
        let view = View {
            camera: &camera,
            width: f64::from(rect.width()),
            height: f64::from(rect.height()),
        };
        let screen = |p: DVec3| {
            view.project(p)
                .map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        // Take it by its grip and pull it 40 points on: along the ring for
        // a ring, along the arrow otherwise.
        let (from, to) = if handle.ring {
            let (points, grip) =
                crate::handles::ring_on_screen(&handle, Default::default(), &screen).unwrap();
            let next = points
                .iter()
                .copied()
                .find(|p| (p.distance(grip) - 40.0).abs() < 12.0)
                .unwrap();
            (grip, next)
        } else {
            let (base, tip) =
                crate::handles::on_screen(&handle, Default::default(), &screen).unwrap();
            // The scale grip is in the middle: it is pulled the way it
            // scales, not along an arrow drawn.
            let way = screen(handle.origin + handle.direction).unwrap() - base;
            (tip, tip + way.normalized() * 40.0)
        };
        let press = |h: &mut Harness<'static, ShapeItApp>, at: egui::Pos2, pressed: bool| {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
        };
        h.event(egui::Event::PointerMoved(from));
        h.step();
        press(&mut h, from, true);
        h.step();
        for k in 1..=5 {
            h.event(egui::Event::PointerMoved(
                from + (to - from) * (k as f32 / 5.0),
            ));
            h.step();
            let ctx = h.ctx.clone();
            h.state_mut().workspace.wait(&ctx);
        }
        // While the button is down the body is only drawn moved: the
        // model is not touched.
        assert_eq!(h.state().workspace.document().steps.len(), steps);
        let (body, mesh, matrix) = h.state().live.clone().unwrap();
        assert_eq!(body, block);
        let expected: Vec<DVec3> = mesh
            .positions
            .iter()
            .map(|p| matrix.transform_point3(DVec3::from(p.map(f64::from))))
            .collect();
        press(&mut h, to, false);
        settle(&mut h);
        h.step();
        assert!(h.state().live.is_none(), "{:?}", handle.grip);
        // What was drawn is what was built.
        let built = &h.state().workspace.built.meshes[&block];
        let bounds = |points: &[DVec3]| {
            points.iter().fold(
                (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)),
                |(lo, hi), &p| (lo.min(p), hi.max(p)),
            )
        };
        let now: Vec<DVec3> = built
            .positions
            .iter()
            .map(|p| DVec3::from(p.map(f64::from)))
            .collect();
        let (a, b) = (bounds(&expected), bounds(&now));
        assert!(
            a.0.abs_diff_eq(b.0, 0.05) && a.1.abs_diff_eq(b.1, 0.05),
            "{:?}: drawn {a:?}, built {b:?}",
            handle.grip
        );
        let document = h.state().workspace.document();
        assert_eq!(document.steps.len(), steps + 1, "{:?}", handle.grip);
        assert!(h.state().workspace.built.errors.is_empty());
        // Still picked, or picked anew: the same edge clicked twice would
        // let it go.
        h.state_mut().workspace.select(None, false);
        h.state_mut()
            .workspace
            .pick_part(Some((block, Part::Edge(0))), false);
        settle(&mut h);
    }
}

#[test]
fn a_face_an_edge_and_a_corner_are_moved_by_themselves() {
    use crate::handles::Grip;
    use crate::viewport::HandleEvent;
    use shapeit_document::commands::Part;

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    h.get_by_label("Close").click();
    settle(&mut h);
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [10, 10, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let block = h.state().workspace.document().steps[0].id;
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, shapeit_commands::CommandId::ViewElements);
    assert!(h.state().viewport.elements);

    let volume = |h: &Harness<'static, ShapeItApp>| h.state().workspace.built.mass[&block].volume;
    for part in [Part::Face(0), Part::Edge(0), Part::Vertex(0)] {
        h.state_mut()
            .workspace
            .pick_part(Some((block, part)), false);
        let handles = crate::handles::element_handles(&h.state().workspace);
        assert_eq!(handles.len(), 3, "{part:?}");
        // Pull it out along every axis in turn until the volume changes:
        // some axes only slide a face within itself.
        let before = volume(&h);
        let mut changed = false;
        for handle in handles {
            let Grip::Element { .. } = handle.grip else {
                panic!("{:?}", handle.grip);
            };
            h.state_mut().handle_event(HandleEvent::Start(handle.grip));
            h.state_mut().handle_event(HandleEvent::Drag(4.0));
            settle(&mut h);
            h.state_mut().handle_event(HandleEvent::End);
            settle(&mut h);
            h.step();
            settle(&mut h);
            assert!(h.state().feature.is_none(), "the card closes on release");
            assert!(h.state().workspace.built.errors.is_empty());
            changed = (volume(&h) - before).abs() > 1.0;
            h.state_mut()
                .run_command(&ctx, shapeit_commands::CommandId::Undo);
            settle(&mut h);
            if changed {
                break;
            }
            h.state_mut()
                .workspace
                .pick_part(Some((block, part)), false);
        }
        assert!(changed, "{part:?}");
        h.state_mut().workspace.select(None, false);
    }
}

#[test]
fn a_body_made_while_one_is_shown_alone_is_shown_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let first: Vec<_> = h.state().workspace.built.meshes.keys().copied().collect();
    h.state_mut().workspace.selection = first.to_vec();
    h.state_mut().isolate(false);
    h.state_mut().run_command(&ctx, CommandId::AddBox);
    h.state_mut().place(None);
    settle(&mut h);
    let w = &h.state().workspace;
    assert_eq!(w.built.meshes.len(), 2);
    assert!(w.built.meshes.keys().all(|&id| !w.left_out(id)));
}

#[test]
fn an_extrusion_does_not_cut_what_is_not_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'static, ShapeItApp>, name: &str, args: serde_json::Value| {
        let c = shapeit_document::commands::command(h.state().workspace.document(), name, &args)
            .unwrap();
        h.state_mut()
            .workspace
            .change(name, |d| shapeit_document::commands::apply(d, c));
    };
    // A circle drawn through the box, seen as part of it.
    run(&mut h, "sketch.new", serde_json::json!({"plane": "xy"}));
    let sketch = h.state().workspace.document().steps.last().unwrap().id.0;
    run(
        &mut h,
        "sketch.circle",
        serde_json::json!({"sketch": format!("s{sketch}"), "center": [0, 0], "radius": 3}),
    );
    settle(&mut h);
    let cuts = |h: &mut Harness<'static, ShapeItApp>| {
        h.state_mut().run_command(&ctx, CommandId::Extrude);
        settle(h);
        let cuts = h.state().feature.as_ref().unwrap().cuts;
        h.state_mut()
            .feature_action(crate::feature_card::CardAction::Cancel);
        settle(h);
        cuts
    };
    assert!(cuts(&mut h).is_some());
    h.state_mut().workspace.isolation = Some(crate::section::Isolation {
        keep: Default::default(),
        ghost: false,
        glass: false,
    });
    assert!(cuts(&mut h).is_none());
}

#[test]
fn clicking_the_name_of_a_body_lets_typing_replace_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(Some(body), false);
    settle(&mut h);
    let label = h.state().tr.tr("body-name");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, &label)
        .click();
    settle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, &label)
        .type_text("Lid");
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().object_name(body), "Lid");
}

#[test]
fn a_row_of_the_object_list_is_picked_right_of_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = with_a_box(dir.path());
    let body = *h.state().workspace.built.meshes.keys().next().unwrap();
    h.state_mut().workspace.select(None, false);
    settle(&mut h);
    let name = h.state().object_name(body);
    let row = h.get_by_label(&name).rect();
    assert!(row.width() > 120.0, "the row is {} wide", row.width());
    let at = egui::pos2(row.right() - 4.0, row.center().y);
    for pressed in [true, false] {
        h.hover_at(at);
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    assert_eq!(h.state().workspace.selection, vec![body]);
}

#[test]
fn a_sketch_gives_back_the_view_it_turned() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    let before = h.state().viewport.heading();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.state_mut().viewport.camera.distance /= 10.0;
    let looking = h.state().viewport.heading();
    assert!((looking.pitch - before.pitch).abs() > 0.1);
    h.state_mut()
        .sketch_action(crate::sketch_mode::SketchAction::Exit);
    settle(&mut h);
    let after = h.state().viewport.heading();
    assert!((after.pitch - before.pitch).abs() < 1e-9);
    assert!((after.yaw - before.yaw).abs() < 1e-9);
    assert!((after.distance - before.distance).abs() < 1e-9);
}

#[test]
fn regions_of_a_sketch_are_gathered_click_by_click() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run_steps(40);
    let step = h.state().sketch.as_ref().unwrap().step;
    for corner in [0, 30] {
        h.state_mut()
            .sketch_action(crate::sketch_mode::SketchAction::Run(
                "sketch.rectangle",
                serde_json::json!({
                    "sketch": format!("s{}", step.0),
                    "corner": [corner, 0],
                    "opposite": [corner + 20, 15]
                }),
            ));
    }
    h.key_press(egui::Key::S);
    h.run_steps(3);
    let chosen =
        |h: &Harness<'static, ShapeItApp>| h.state().sketch.as_ref().unwrap().regions.len();
    let left = on_screen(&h, [6.0, 4.0]);
    let right = on_screen(&h, [36.0, 4.0]);
    click_at(&mut h, left);
    h.run_steps(30);
    click_at(&mut h, right);
    assert_eq!(chosen(&h), 2, "a second click adds, without Shift");
    h.run_steps(30);
    click_at(&mut h, left);
    assert_eq!(chosen(&h), 1, "a click on a chosen one takes it back");
    h.run_steps(30);
    let away = on_screen(&h, [25.0, 27.0]);
    click_at(&mut h, away);
    assert_eq!(chosen(&h), 0, "a click beside them all lets them go");
}

#[test]
fn recovered_work_is_saved_back_to_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let autosaves = Paths::portable_in(dir.path()).data.join("autosave");
    let file = dir.path().join("bracket.shapeit");
    let mut d = shapeit_document::Document::new();
    shapeit_document::file::save(&d, &file).unwrap();
    // A run that crashed with a box added and not saved.
    let c = shapeit_document::commands::command(
        &d,
        "model.box",
        &serde_json::json!({"size": [10, 10, 10]}),
    )
    .unwrap();
    shapeit_document::commands::apply(&mut d, c);
    let saver = shapeit_document::autosave::Autosave::start(&autosaves).unwrap();
    saver.write(&d, Some(&file), "bracket").unwrap();
    saver.abandon();
    let mut app = app_in(dir.path());
    app.find_orphans();
    let mut h = harness(app);
    h.run();
    h.get_by_label("Open").click();
    settle(&mut h);
    assert_eq!(h.state().workspace.path.as_deref(), Some(file.as_path()));
    assert_eq!(h.state().workspace.name().as_deref(), Some("bracket"));
    assert!(h.state().workspace.editor.is_dirty());
}

#[test]
fn the_finder_stays_open_after_the_click_that_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    settle(&mut h);
    let label = h.state().tr.tr("top-search");
    // A mouse, not a press through accessibility: the pointer is there
    // and the click is a press and a release.
    let at = h.get_by_label(&label).rect().center();
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.step();
    h.step();
    h.step();
    assert!(h.state().scripts.find.is_some());
}

/// A slow frame hands a click and the typing after it over together: the
/// field clicked still gets all of it, in place of what it held.
#[test]
fn what_is_typed_right_after_a_click_waits_for_the_field_to_take_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let c = shapeit_document::commands::command(
        h.state().workspace.document(),
        "model.box",
        &serde_json::json!({"size": [20, 30, 10]}),
    )
    .unwrap();
    h.state_mut()
        .workspace
        .change("box", |d| shapeit_document::commands::apply(d, c));
    settle(&mut h);
    let body = h.state().workspace.document().steps[0].id;
    h.state_mut().workspace.selection = vec![body];
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::MoveBody);
    settle(&mut h);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let at = h
        .get_by_role(egui::accesskit::Role::TextInput)
        .rect()
        .center();
    h.event(egui::Event::PointerMoved(at));
    h.step();
    let mut input = egui::RawInput::default();
    for _ in 0..3 {
        for pressed in [true, false] {
            input.events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
    }
    input.events.push(egui::Event::Text("1".into()));
    input.events.push(egui::Event::Text("2".into()));
    // The harness does not call the hook itself.
    let mut held = crate::input_order::Held::default();
    assert!(held.order(&mut input));
    h.input_mut().events.append(&mut input.events);
    h.step();
    assert!(!held.order(&mut input));
    h.input_mut().events.append(&mut input.events);
    h.run_steps(3);
    assert_eq!(h.state().feature.as_ref().unwrap().distance, "12");
}

fn drop_row(h: &mut Harness<'static, ShapeItApp>, what: &str, onto: &str) {
    let at = |h: &Harness<'static, ShapeItApp>, label: &str| h.get_by_label(label).rect().center();
    let (from, to) = (at(h, what), at(h, onto));
    let press = |h: &mut Harness<'static, ShapeItApp>, pos: egui::Pos2, pressed: bool| {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    };
    h.event(egui::Event::PointerMoved(from));
    h.step();
    press(h, from, true);
    for k in 1..=4 {
        h.event(egui::Event::PointerMoved(
            from + (to - from) * (k as f32 / 4.0),
        ));
        h.step();
    }
    press(h, to, false);
    settle(h);
}

/// Boxes "A", "B" and so on in a row.
fn named_boxes(
    h: &mut Harness<'static, ShapeItApp>,
    names: &[&str],
) -> Vec<shapeit_document::StepId> {
    let mut ids = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let c = shapeit_document::commands::command(
            h.state().workspace.document(),
            "model.box",
            &serde_json::json!({"size": [10, 10, 10], "at": [i * 20, 0, 0]}),
        )
        .unwrap();
        ids.push(h.state_mut().workspace.change("box", |d| {
            let id = shapeit_document::commands::apply(d, c);
            d.look_mut(id).name = (*name).to_owned();
            id
        }));
    }
    settle(h);
    ids
}

#[test]
fn a_body_dropped_on_another_goes_along_with_it() {
    use shapeit_document::Operation;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ids = named_boxes(&mut h, &["Block", "Head", "Valve"]);
    drop_row(&mut h, "Head", "Block");
    drop_row(&mut h, "Valve", "Head");
    let parents = h.state().workspace.document().parents();
    assert_eq!(parents.get(&ids[1]), Some(&ids[0]));
    assert_eq!(parents.get(&ids[2]), Some(&ids[1]));
    // The parent on its own child is refused.
    drop_row(&mut h, "Block", "Valve");
    assert_eq!(h.state().workspace.document().parents(), parents);
    // The children stand further in, below it.
    let left = |h: &Harness<'static, ShapeItApp>, n: &str| h.get_by_label(n).rect().left();
    assert!(left(&h, "Block") < left(&h, "Head") && left(&h, "Head") < left(&h, "Valve"));

    // Moved in the card, the block takes both along; one undo puts all back.
    h.get_by_label("Block").click();
    settle(&mut h);
    let steps = h.state().workspace.document().steps.len();
    h.state_mut().start_move();
    settle(&mut h);
    h.state_mut()
        .feature_action(crate::feature_card::CardAction::Apply);
    settle(&mut h);
    let Operation::Move { bodies, .. } = &h.state().workspace.document().steps[steps].operation
    else {
        panic!()
    };
    assert_eq!(*bodies, ids);
    h.state_mut().workspace.undo();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().steps.len(), steps);

    // Folded, they are not in the list; parted, it stands by itself.
    h.get_by_label("Fold: Block").click();
    settle(&mut h);
    assert!(h.query_by_label("Head").is_none());
    h.get_by_label("Unfold: Block").click();
    settle(&mut h);
    h.get_by_label("Head").click_secondary();
    settle(&mut h);
    h.get_by_label("Part from its parent").click();
    settle(&mut h);
    let parents = h.state().workspace.document().parents();
    assert_eq!(parents.len(), 1, "the valve stays under the head");
    assert_eq!(parents.get(&ids[2]), Some(&ids[1]));
}

#[test]
fn a_selection_is_put_under_a_body_and_in_a_group_from_the_menu() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ids = named_boxes(&mut h, &["Block", "Bolt", "Nut", "Pump"]);
    let pick = |h: &mut Harness<'static, ShapeItApp>, some: &[shapeit_document::StepId]| {
        h.state_mut().workspace.select(None, false);
        for id in some {
            h.state_mut().workspace.select(Some(*id), true);
        }
        settle(h);
    };
    pick(&mut h, &ids[..3]);
    h.get_by_label("Block").click_secondary();
    settle(&mut h);
    h.get_by_label_contains("Make the selected children of")
        .click();
    settle(&mut h);
    assert_eq!(h.state().workspace.document().parents().len(), 2);
    // A new group asks for its name at once; the children come with the
    // block.
    pick(&mut h, &ids[..1]);
    h.get_by_label("Block").click_secondary();
    settle(&mut h);
    h.get_by_label("Group together").click();
    settle(&mut h);
    assert!(h.state().objects_ui.renaming());
    for c in "Body group".chars() {
        h.event(egui::Event::Text(c.to_string()));
    }
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    h.get_by_label("Body group").click_secondary();
    settle(&mut h);
    h.get_by_label("Select the whole group").click();
    settle(&mut h);
    let mut picked = h.state().workspace.selection.to_vec();
    picked.sort();
    assert_eq!(picked, ids[..3]);
    assert_eq!(h.state().workspace.document().parents().len(), 2);
    // Grouped by itself, a child leaves its parent.
    pick(&mut h, &[]);
    drop_row(&mut h, "Nut", "Body group");
    assert_eq!(h.state().workspace.document().parents().len(), 1);
}

#[test]
fn a_size_with_a_sign_is_drawn_its_way_wherever_the_pointer_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, CommandId::NewSketch);
    settle(&mut h);
    h.run();
    h.key_press(egui::Key::R);
    h.step();
    let centre = h.state().viewport.last.as_ref().unwrap().0.center();
    // The pointer is to the lower right of the zero point.
    h.event(egui::Event::PointerMoved(centre + egui::vec2(200.0, 150.0)));
    h.step();
    for text in ["0;0", "-30;+20"] {
        for c in text.chars() {
            h.event(egui::Event::Text(c.to_string()));
        }
        h.key_press(egui::Key::Enter);
        settle(&mut h);
    }
    let shapeit_document::Operation::Sketch { sketch } =
        &h.state().workspace.document().steps[0].operation
    else {
        panic!()
    };
    assert_eq!(sketch.curves.len(), 4);
    let all: Vec<[f64; 2]> = sketch.points.iter().map(|p| p.at).collect();
    let low = all
        .iter()
        .fold([f64::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
    let high = all
        .iter()
        .fold([f64::MIN; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]);
    assert_eq!((low, high), ([-30.0, 0.0], [0.0, 20.0]));
}

#[test]
fn the_name_of_a_new_group_is_asked_for_in_sight() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_in(dir.path()));
    let names: Vec<String> = (1..=70).map(|n| format!("Part {n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    named_boxes(&mut h, &names);
    let over = h.get_by_label("Part 3").rect().center();
    h.event(egui::Event::PointerMoved(over));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -5000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    for _ in 0..30 {
        h.step();
    }
    h.get_by_label("Part 70").click_secondary();
    settle(&mut h);
    h.get_by_label("Group together").click();
    for _ in 0..60 {
        h.step();
    }
    let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Rename");
    let screen = h.ctx.content_rect();
    assert!(screen.contains_rect(field.rect()), "{:?}", field.rect());
}
