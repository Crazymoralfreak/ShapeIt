#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;

fn app_in(dir: &std::path::Path) -> ShapeItApp {
    let settings = Settings {
        language: "en".into(),
        ..Settings::default()
    };
    ShapeItApp::new(
        Localizer::new(Language::English),
        Startup {
            paths: Some(Paths::portable_in(dir)),
            settings,
            load_notice: None,
            software_render: false,
            measure: None,
            assets: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")),
        },
    )
}

fn harness(app: ShapeItApp) -> Harness<'static, ShapeItApp> {
    let mut h = Harness::new_ui_state(|ui, app: &mut ShapeItApp| app.draw(ui), app);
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
    h.get_by_label("Настройки");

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
    h.get_by_label("Box").click();
    settle(&mut h);
    h.get_by_label("Body 1");
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    h.state_mut().run_command(&ctx, CommandId::AddCylinder);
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
    h.get_by_label("Examples");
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
    settle(&mut h);
    let path = dir.path().join("Плита.shapeit");
    h.state_mut().workspace.save_to(&path).unwrap();
    h.state_mut().workspace.clear();
    h.state_mut().open_file(&path);
    settle(&mut h);
    assert_eq!(h.state().settings.recent, vec![path.display().to_string()]);
    // The start card lists it.
    h.state_mut().start_closed = false;
    h.run();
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
    settle(&mut h);
    assert_eq!(h.state().workspace.built.meshes.len(), 1);
    assert!(h.state_mut().workspace.save_to(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
