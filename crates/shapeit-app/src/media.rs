//! Pictures for the README (plan §3.5), taken from the window itself drawn
//! without a screen, so they never fall behind the program:
//!
//! `cargo xtask media` writes them into `docs/media/`.

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;
use shapeit_commands::CommandId;
use shapeit_serve_protocol::Size;

use crate::serve::{paint, png, render_state};
use crate::{ShapeItApp, Startup, language_of};

const SIZE: Size = Size {
    width: 1360.0,
    height: 850.0,
    pixels_per_point: 1.0,
};
/// The animation is this wide, to stay small.
const GIF_WIDTH: u32 = 900;

struct Studio {
    ctx: egui::Context,
    app: ShapeItApp,
    render: eframe::egui_wgpu::RenderState,
    started: Instant,
    time: f64,
}

impl Studio {
    fn new(language: &str, theme: &str, data: &Path) -> Self {
        let render = render_state(false).unwrap();
        let settings = shapeit_settings::Settings {
            language: language.to_owned(),
            theme: theme.to_owned(),
            ..shapeit_settings::Settings::default()
        };
        let _ = data;
        let startup = Startup {
            paths: None,
            settings,
            load_notice: None,
            software_render: false,
            measure: None,
            assets: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")),
            open: None,
        };
        let tr = shapeit_i18n::Localizer::new(language_of(&startup.settings));
        let ctx = egui::Context::default();
        let mut app = ShapeItApp::new(tr, startup);
        app.headless = true;
        app.secrets = std::sync::Arc::new(shapeit_secrets::MemoryStore::default());
        app.render = Some(render.clone());
        app.start_closed = true;
        app.apply_theme(&ctx);
        Self {
            ctx,
            app,
            render,
            started: Instant::now(),
            time: 0.0,
        }
    }

    fn frame(&mut self) -> Vec<u8> {
        self.time += 0.05;
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(SIZE.width, SIZE.height),
            )),
            time: Some(self.time),
            focused: true,
            max_texture_side: Some(self.render.device.limits().max_texture_dimension_2d as usize),
            ..Default::default()
        };
        if let Some(viewport) = raw.viewports.get_mut(&egui::ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(1.0);
        }
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(raw, |ui| app.draw(ui));
        let pixels = paint(&self.render, &self.ctx, &output, SIZE).unwrap();
        output.textures_delta.clear();
        pixels
    }

    /// Runs frames until the model is built and the window has settled.
    fn settle(&mut self) -> Vec<u8> {
        let limit = self.started.elapsed() + Duration::from_secs(120);
        let mut calm = 0;
        loop {
            let pixels = self.frame();
            calm = if self.app.workspace.busy() {
                0
            } else {
                calm + 1
            };
            if calm > 8 || self.started.elapsed() > limit {
                return pixels;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn command(&mut self, id: CommandId) {
        let ctx = self.ctx.clone();
        self.app.run_command(&ctx, id);
    }

    fn run(&mut self, name: &str, args: serde_json::Value) {
        if shapeit_document::variables::is_variable_command(name) {
            return;
        }
        let made = shapeit_document::commands::command(self.app.workspace.document(), name, &args)
            .unwrap_or_else(|e| panic!("{name}: {}", e.message));
        self.app
            .workspace
            .change("media", |d| shapeit_document::commands::apply(d, made));
        self.settle();
    }

    fn open(&mut self, example: &str) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/examples")
            .join(example);
        let document = shapeit_document::file::load(&path).unwrap();
        self.app.workspace.change("media", |d| *d = document);
        self.settle();
        self.command(CommandId::ViewIsometric);
        self.command(CommandId::ViewFrame);
        self.settle();
    }

    fn shot(&mut self, out: &Path) {
        let pixels = self.settle();
        std::fs::write(out, png(&pixels, SIZE.pixels()).unwrap()).unwrap();
    }
}

struct Film {
    encoder: image::codecs::gif::GifEncoder<std::fs::File>,
}

impl Film {
    fn new(out: &Path) -> Self {
        let mut encoder =
            image::codecs::gif::GifEncoder::new_with_speed(std::fs::File::create(out).unwrap(), 20);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .unwrap();
        Self { encoder }
    }

    /// Adds the picture, held for `milliseconds`.
    fn add(&mut self, pixels: Vec<u8>, milliseconds: u32) {
        let [width, height] = SIZE.pixels();
        let full = image::RgbaImage::from_raw(width, height, pixels).unwrap();
        let small = image::imageops::resize(
            &full,
            GIF_WIDTH,
            GIF_WIDTH * height / width,
            image::imageops::FilterType::Triangle,
        );
        self.encoder
            .encode_frame(image::Frame::from_parts(
                small,
                0,
                0,
                image::Delay::from_numer_denom_ms(milliseconds, 1),
            ))
            .unwrap();
    }
}

/// From a sketch to a finished part, turned round.
fn hero(out: &Path, language: &str, data: &Path) {
    use serde_json::json;
    let mut studio = Studio::new(language, "dark", data);
    let mut film = Film::new(out);
    studio.settle();
    studio.run("sketch.new", json!({}));
    // A sketch is drawn while it is being edited, so the film starts there.
    studio.app.edit_sketch(shapeit_document::StepId(1));
    studio.settle();
    for (name, args) in [
        (
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [-40, -25], "opposite": [40, 25]}),
        ),
        (
            "sketch.circle",
            json!({"sketch": "s1", "center": [0, 0], "radius": 12}),
        ),
    ] {
        studio.run(name, args);
        film.add(studio.settle(), 1100);
    }
    studio.app.sketch = None;
    studio.command(CommandId::ViewIsometric);
    studio.run(
        "model.extrude",
        json!({"sketch": "s1", "distance": 16, "regions": [[-30, 0]]}),
    );
    studio.command(CommandId::ViewFrame);
    film.add(studio.settle(), 1100);
    studio.run(
        "model.fillet",
        json!({"body": "b2", "radius": 4,
               "edges": [[40, 25, 8], [-40, 25, 8], [40, -25, 8], [-40, -25, 8]]}),
    );
    film.add(studio.settle(), 1100);
    studio.run(
        "model.hole",
        json!({"body": "b2", "at": [28, 14, 16], "diameter": 6.6}),
    );
    film.add(studio.settle(), 900);
    studio.run(
        "model.hole",
        json!({"body": "b2", "at": [-28, -14, 16], "diameter": 6.6}),
    );
    film.add(studio.settle(), 900);
    for _ in 0..36 {
        studio.app.viewport.camera.yaw += std::f64::consts::TAU / 36.0;
        let pixels = studio.frame();
        film.add(pixels, 120);
    }
}

fn screens(out: &Path, language: &str, data: &Path) {
    let suffix = if language == "ru" { "ru" } else { "en" };
    let file = |name: &str| out.join(format!("{name}-{suffix}.png"));
    for theme in ["dark", "light"] {
        let mut studio = Studio::new(language, theme, data);
        studio.open("gear-pair.shapeit");
        studio.shot(&file(&format!("modelling-{theme}")));
    }
    let shoot = |name: &str, example: &str, command: CommandId| {
        let mut studio = Studio::new(language, "dark", data);
        studio.open(example);
        studio.command(command);
        studio.shot(&file(name));
    };
    shoot("drawing", "bracket.shapeit", CommandId::Drawing);
    shoot("sheet", "sheet-corner.shapeit", CommandId::FlatPattern);
    shoot("printing", "lidded-box.shapeit", CommandId::PrintEstimate);
    shoot("assembly", "shelf.shapeit", CommandId::Assembly);
    shoot("machining", "organiser.shapeit", CommandId::Machining);
    shoot("strength", "bracket.shapeit", CommandId::Strength);
}

#[test]
#[ignore = "writes docs/media; run by `cargo xtask media`"]
fn make_media() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/media");
    std::fs::create_dir_all(&out).unwrap();
    let data = tempfile::tempdir().unwrap();
    for language in ["en", "ru"] {
        hero(
            &out.join(format!("hero-{language}.gif")),
            language,
            data.path(),
        );
        screens(&out, language, data.path());
    }
    // Each picture stays small enough for a README.
    for entry in std::fs::read_dir(&out).unwrap() {
        let entry = entry.unwrap();
        let size = entry.metadata().unwrap().len();
        assert!(
            size <= 5 * 1024 * 1024,
            "{}: {size} bytes",
            entry.path().display()
        );
    }
}
