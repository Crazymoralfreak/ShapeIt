//! The start screen: the whole window while there is nothing to look at.
//! Big actions, recent documents with a picture of each, examples and
//! lessons as cards.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{self, RichText};
use shapeit_commands::CommandId;
use shapeit_document::Document;
use shapeit_ui_kit::Palette;

use crate::{ShapeItApp, examples, model_ui};

/// The program's name; the same in every language.
const NAME: &str = "ShapeIt";
/// How many pictures are being made at once.
const AT_ONCE: usize = 2;
/// The side of a picture in pixels, twice what is shown so edges are smooth.
const SIDE: usize = 280;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Home,
    Examples,
    Lessons,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Recent(PathBuf),
    Example(usize),
    /// The model as it stood after a step, by a mark of the steps to there.
    Step(u64),
}

/// A model seen from a corner: how much light each pixel of a square gets,
/// none where there is nothing.
pub type Picture = Vec<Option<f32>>;

/// A triangle on the picture plane: corners, light, and how near each is.
type Flat = ([[f32; 2]; 3], f32, [f32; 3]);

enum Thumb {
    Making,
    /// With the texture painted in the colour it was last shown in.
    Made(Picture, Option<(egui::Color32, egui::TextureHandle)>),
}

pub struct StartUi {
    pub page: Page,
    /// Off where pictures would only cost time (the window tests).
    pub pictures: bool,
    thumbs: HashMap<Key, Thumb>,
    made: mpsc::Receiver<(Key, Picture)>,
    make: mpsc::Sender<(Key, Picture)>,
}

impl Default for StartUi {
    fn default() -> Self {
        let (make, made) = mpsc::channel();
        Self {
            page: Page::Home,
            pictures: true,
            thumbs: HashMap::new(),
            made,
            make,
        }
    }
}

/// Draws the model of `document` in outline: an isometric view.
pub fn picture(document: &Document) -> Picture {
    let mut model = shapeit_document::regen::Model::new();
    model.rebuild_all(document);
    let view = normal([1.0, -1.0, 0.8]);
    let right = normal(cross([0.0, 0.0, 1.0], view));
    let up = cross(view, right);
    let light = normal([0.3, -0.6, 0.75]);
    let mut all = Vec::new();
    for (id, body) in model.bodies() {
        if document.looks.get(&id).is_some_and(|l| l.hidden) {
            continue;
        }
        let meshed = body.clone();
        let Ok(mesh) = shapeit_core::isolate::run(
            shapeit_core::isolate::DEFAULT_LIMIT,
            &shapeit_core::isolate::Cancel::new(),
            move || {
                let size = meshed.mass_properties(0.5);
                let span = (0..3)
                    .map(|i| size.max[i] - size.min[i])
                    .fold(1.0, f64::max);
                Ok(meshed.mesh(span / 100.0))
            },
        ) else {
            continue;
        };
        for t in mesh.indices.as_chunks::<3>().0 {
            let p: [[f32; 3]; 3] = std::array::from_fn(|i| {
                mesh.positions
                    .get(t[i] as usize)
                    .copied()
                    .unwrap_or_default()
            });
            let n = normal(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            if dot(n, view) <= 0.0 {
                continue;
            }
            let flat = p.map(|p| [dot(p, right), -dot(p, up)]);
            let depth = p.map(|p| dot(p, view));
            all.push((flat, 0.35 + 0.65 * dot(n, light).max(0.0), depth));
        }
    }
    raster(&all)
}

/// Paints the triangles into the square with a depth buffer.
fn raster(all: &[Flat]) -> Picture {
    // Fit into the square, keeping the shape.
    let mut low = [f32::MAX; 2];
    let mut high = [f32::MIN; 2];
    for (t, ..) in all {
        for p in t {
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
    }
    let span = (high[0] - low[0]).max(high[1] - low[1]).max(1e-3);
    let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let side = SIDE as f32;
    let mut picture = vec![None; SIDE * SIDE];
    let mut nearest = vec![f32::MIN; SIDE * SIDE];
    for (triangle, shade, depth) in all {
        let p = triangle.map(|p| [0, 1].map(|i| (0.5 + (p[i] - middle[i]) / span) * (side - 1.0)));
        let area =
            (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        if area.abs() < 1e-6 {
            continue;
        }
        let from = |i: usize| p.iter().map(|p| p[i]).fold(f32::MAX, f32::min).max(0.0) as usize;
        let to =
            |i: usize| (p.iter().map(|p| p[i]).fold(0.0, f32::max).ceil() as usize).min(SIDE - 1);
        for y in from(1)..=to(1) {
            for x in from(0)..=to(0) {
                let at = [x as f32, y as f32];
                let weight = |a: usize, b: usize| {
                    ((p[b][0] - p[a][0]) * (at[1] - p[a][1])
                        - (p[b][1] - p[a][1]) * (at[0] - p[a][0]))
                        / area
                };
                let w = [weight(1, 2), weight(2, 0), weight(0, 1)];
                if w.iter().any(|w| *w < -0.002) {
                    continue;
                }
                let z = w[0] * depth[0] + w[1] * depth[1] + w[2] * depth[2];
                let k = y * SIDE + x;
                if z > nearest[k] {
                    nearest[k] = z;
                    picture[k] = Some(*shade);
                }
            }
        }
    }
    picture
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normal(a: [f32; 3]) -> [f32; 3] {
    let length = dot(a, a).sqrt().max(1e-12);
    a.map(|v| v / length)
}

fn page_key(page: Page) -> &'static str {
    match page {
        Page::Home => "start-heading",
        Page::Examples => "start-examples",
        Page::Lessons => "start-lessons",
    }
}

/// A card: a picture or a sign over a title and a line under it.
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut egui::Ui,
    palette: &Palette,
    size: egui::Vec2,
    title: &str,
    about: &str,
    picture: Option<egui::TextureId>,
    sign: Option<CommandId>,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, title));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter_at(rect);
    let lit = enabled && (response.hovered() || response.has_focus());
    painter.rect_filled(rect, 12.0, palette.surface_raised);
    painter.rect_stroke(
        rect,
        12.0,
        egui::Stroke::new(
            if lit { 2.0 } else { 1.0 },
            if lit {
                palette.accent
            } else {
                palette.text_muted.gamma_multiply(0.35)
            },
        ),
        egui::StrokeKind::Inside,
    );
    let ink = if enabled {
        palette.text
    } else {
        palette.text_muted
    };
    let inner = rect.shrink(10.0);
    let text_height = if about.is_empty() { 22.0 } else { 54.0 };
    let top = egui::Rect::from_min_max(
        inner.min,
        egui::pos2(inner.right(), inner.bottom() - text_height),
    );
    if let Some(picture) = picture {
        let side = top.width().min(top.height());
        let square = egui::Rect::from_center_size(top.center(), egui::Vec2::splat(side));
        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        painter.image(picture, square, whole, shapeit_ui_kit::UNTINTED);
    } else if let Some(sign) = sign {
        let icon = egui::Rect::from_center_size(top.center(), egui::Vec2::splat(30.0));
        crate::toolbar::paint(
            &painter,
            sign,
            icon,
            palette.accent,
            palette.accent,
            palette.surface_raised,
        );
    }
    let mut at = egui::pos2(inner.left(), top.bottom() + 2.0);
    let title_font = egui::FontId::proportional(14.0);
    let mut job = egui::text::LayoutJob::single_section(
        title.to_owned(),
        egui::TextFormat::simple(title_font, ink),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(inner.width());
    let laid = painter.layout_job(job);
    painter.galley(at, laid.clone(), ink);
    at.y += laid.size().y + 2.0;
    if !about.is_empty() {
        let mut job = egui::text::LayoutJob::single_section(
            about.to_owned(),
            egui::TextFormat::simple(egui::FontId::proportional(11.5), palette.text_muted),
        );
        job.wrap.max_width = inner.width();
        job.wrap.max_rows = 2;
        let laid = painter.layout_job(job);
        painter.galley(at, laid, palette.text_muted);
    }
    response
}

impl ShapeItApp {
    /// Whether the start screen stands in for the workspace. Once there is
    /// something to look at it does not come back by itself.
    pub(crate) fn start_screen_shown(&mut self) -> bool {
        if self.start_closed {
            return false;
        }
        let document = self.workspace.document();
        let empty = document.steps.is_empty() && document.variants.is_empty();
        let shown = empty
            && self.sketch.is_none()
            && self.feature.is_none()
            && self.viewport.placing.is_none()
            && self.workspace.proposal.is_none();
        if !shown {
            self.start_closed = true;
        }
        shown
    }

    /// Takes in the pictures the background has finished.
    fn collect_pictures(&mut self) {
        while let Ok((key, picture)) = self.start.made.try_recv() {
            self.start.thumbs.insert(key, Thumb::Made(picture, None));
        }
    }

    pub(crate) fn start_screen(&mut self, root: &mut egui::Ui, palette: &Palette) {
        let ctx = root.ctx().clone();
        self.collect_pictures();
        egui::Panel::left("start-nav")
            .resizable(false)
            .exact_size(168.0)
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(root, |ui| {
                ui.heading(NAME);
                ui.add_space(10.0);
                let width = ui.available_width();
                for page in [Page::Home, Page::Examples, Page::Lessons] {
                    let text = self.tr.tr(page_key(page));
                    let button = egui::Button::selectable(self.start.page == page, text)
                        .min_size(egui::vec2(width, 30.0));
                    if ui.add(button).clicked() {
                        self.start.page = page;
                    }
                }
                ui.add_space(10.0);
                for (id, text) in [
                    (CommandId::Open, self.tr.tr("start-open")),
                    (CommandId::OpenSettings, self.tr.tr("start-settings")),
                ] {
                    let button = egui::Button::new(text)
                        .frame(false)
                        .min_size(egui::vec2(width, 28.0));
                    if ui.add(button).clicked() {
                        self.run_command(&ctx, id);
                    }
                }
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.surface_sunken)
                    .inner_margin(egui::Margin::same(20)),
            )
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr.tr("start-question"))
                            .size(24.0)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(self.tr.tr("start-close")).clicked() {
                            self.start_closed = true;
                        }
                    });
                });
                ui.add_space(12.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(12.0, 10.0);
                        match self.start.page {
                            Page::Home => {
                                self.start_actions(ui, palette);
                                self.start_recent(ui, palette);
                                self.start_templates(ui, palette);
                                self.start_examples(ui, palette);
                                self.start_lessons(ui, palette);
                            }
                            Page::Examples => self.start_examples(ui, palette),
                            Page::Lessons => self.start_lessons(ui, palette),
                        }
                    });
            });
    }

    fn start_actions(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let ctx = ui.ctx().clone();
        let size = egui::vec2(210.0, 118.0);
        ui.horizontal_wrapped(|ui| {
            let new = self.tr.tr("start-new-document");
            let about = self.tr.tr("start-new-about");
            if card(
                ui,
                palette,
                size,
                &new,
                &about,
                None,
                Some(CommandId::AddBox),
                true,
            )
            .clicked()
            {
                self.ask_or(model_ui::Pending::New, &ctx);
            }
            let sketch = self.tr.tr("start-new-sketch");
            let about = self.tr.tr("start-sketch-about");
            if card(
                ui,
                palette,
                size,
                &sketch,
                &about,
                None,
                Some(CommandId::NewSketch),
                true,
            )
            .clicked()
            {
                self.run_command(&ctx, CommandId::NewSketch);
            }
            let open = self.tr.tr("cmd-open");
            let about = self.tr.tr("start-open-about");
            if card(
                ui,
                palette,
                size,
                &open,
                &about,
                None,
                Some(CommandId::SheetBase),
                true,
            )
            .clicked()
            {
                self.run_command(&ctx, CommandId::Open);
            }
        });
        ui.horizontal(|ui| {
            let label = ui
                .label(self.tr.tr("settings-preset"))
                .on_hover_text(self.tr.tr("settings-preset-hint"))
                .id;
            if self.preset_choice(ui, label) {
                self.save_settings();
            }
        });
    }

    fn section(ui: &mut egui::Ui, palette: &Palette, title: String) {
        ui.add_space(8.0);
        ui.label(RichText::new(title).strong().color(palette.text_muted));
    }

    /// The picture of `key` in the colours of the theme, asked for if it
    /// is not there yet.
    fn thumb(
        &mut self,
        ctx: &egui::Context,
        palette: &Palette,
        key: Key,
        document: impl FnOnce() -> Option<Document> + Send + 'static,
    ) -> Option<egui::TextureId> {
        if !self.start.pictures {
            return None;
        }
        match self.start.thumbs.get(&key) {
            Some(Thumb::Made(..)) => return self.painted(ctx, palette, &key),
            Some(Thumb::Making) => return None,
            None => {}
        }
        let making = self
            .start
            .thumbs
            .values()
            .filter(|t| matches!(t, Thumb::Making))
            .count();
        if making >= AT_ONCE {
            return None;
        }
        self.start.thumbs.insert(key.clone(), Thumb::Making);
        let (send, ctx) = (self.start.make.clone(), ctx.clone());
        std::thread::spawn(move || {
            let made = document().map(|d| picture(&d)).unwrap_or_default();
            if send.send((key, made)).is_ok() {
                ctx.request_repaint();
            }
        });
        None
    }

    /// A picture of the model as it stood after step `index`, made in the
    /// background; `None` until it is there.
    pub(crate) fn step_picture(
        &mut self,
        ctx: &egui::Context,
        palette: &Palette,
        index: usize,
    ) -> Option<egui::TextureId> {
        use std::hash::{Hash as _, Hasher as _};
        self.collect_pictures();
        let steps = self.workspace.document().steps.get(..=index)?;
        let mut mark = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(steps).ok()?.hash(&mut mark);
        let key = Key::Step(mark.finish());
        // The pictures of steps since changed are not wanted again.
        let kept = self.start.thumbs.len();
        if kept > 60 && !self.start.thumbs.contains_key(&key) {
            self.start
                .thumbs
                .retain(|k, t| !matches!((k, t), (Key::Step(_), Thumb::Made(..))));
        }
        let mut document = self.workspace.document().clone();
        document.steps.truncate(index + 1);
        document.rollback = None;
        self.thumb(ctx, palette, key, move || Some(document))
    }

    fn painted(
        &mut self,
        ctx: &egui::Context,
        palette: &Palette,
        key: &Key,
    ) -> Option<egui::TextureId> {
        let Some(Thumb::Made(picture, texture)) = self.start.thumbs.get_mut(key) else {
            return None;
        };
        if let Some((colour, handle)) = texture
            && *colour == palette.accent
        {
            return Some(handle.id());
        }
        if picture.len() != SIDE * SIDE {
            return None;
        }
        let pixels = picture
            .iter()
            .map(|p| {
                p.map_or(egui::Color32::default(), |shade| {
                    palette.surface_raised.lerp_to_gamma(palette.accent, shade)
                })
            })
            .collect();
        let image = egui::ColorImage::new([SIDE, SIDE], pixels);
        let handle = ctx.load_texture("thumbnail", image, egui::TextureOptions::LINEAR);
        let id = handle.id();
        *texture = Some((palette.accent, handle));
        Some(id)
    }

    fn start_recent(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let ctx = ui.ctx().clone();
        Self::section(ui, palette, self.tr.tr("start-recent"));
        if self.settings.recent.is_empty() {
            ui.weak(self.tr.tr("start-empty"));
            return;
        }
        let recent: Vec<PathBuf> = self.settings.recent.iter().map(PathBuf::from).collect();
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            for path in recent {
                let name = path
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let exists = path.is_file();
                let picture = if exists {
                    let from = path.clone();
                    self.thumb(&ctx, palette, Key::Recent(path.clone()), move || {
                        shapeit_document::file::load(&from).ok()
                    })
                } else {
                    None
                };
                let about = if exists {
                    String::new()
                } else {
                    self.tr.tr("start-recent-missing")
                };
                let response = card(
                    ui,
                    palette,
                    egui::vec2(160.0, 150.0),
                    &name,
                    &about,
                    picture,
                    None,
                    exists,
                )
                .on_hover_text(path.display().to_string());
                if response.clicked() {
                    open = Some(path);
                }
            }
        });
        if let Some(path) = open {
            self.ask_or(model_ui::Pending::Open(path), &ctx);
        }
    }

    fn start_templates(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let ctx = ui.ctx().clone();
        Self::section(ui, palette, self.tr.tr("start-templates"));
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for index in 0..crate::templates::COUNT {
                let button = egui::Button::new(self.tr.tr(crate::templates::name_key(index)))
                    .min_size(egui::vec2(190.0, 36.0));
                if ui
                    .add(button)
                    .on_hover_text(self.tr.tr(crate::templates::about_key(index)))
                    .clicked()
                {
                    chosen = Some(index);
                }
            }
        });
        if let Some(index) = chosen {
            self.ask_or(model_ui::Pending::Template(index), &ctx);
        }
    }

    fn start_examples(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let ctx = ui.ctx().clone();
        Self::section(ui, palette, self.tr.tr("start-examples"));
        if self.examples.is_none() {
            self.examples = Some(match &self.assets {
                Some(root) => examples::Examples::open(root).map_err(|e| e.to_string()),
                None => Err(String::new()),
            });
        }
        let language = self.tr.language();
        let list: Vec<(String, String)> = match &self.examples {
            Some(Ok(examples)) => examples
                .list
                .iter()
                .map(|e| {
                    (
                        e.title.get(language).to_owned(),
                        e.about.get(language).to_owned(),
                    )
                })
                .collect(),
            _ => {
                ui.weak(self.tr.tr("start-examples-missing"));
                return;
            }
        };
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for (index, (title, about)) in list.iter().enumerate() {
                let key = Key::Example(index);
                let picture = if self.start.thumbs.contains_key(&key) {
                    self.thumb(&ctx, palette, key, || None)
                } else {
                    let document = match &self.examples {
                        Some(Ok(examples)) => examples
                            .list
                            .get(index)
                            .and_then(|e| examples.document(e).ok()),
                        _ => None,
                    };
                    self.thumb(&ctx, palette, key, move || document)
                };
                if card(
                    ui,
                    palette,
                    egui::vec2(190.0, 170.0),
                    title,
                    about,
                    picture,
                    None,
                    true,
                )
                .clicked()
                {
                    chosen = Some(index);
                }
            }
        });
        if let Some(index) = chosen {
            self.ask_or(model_ui::Pending::Example(index), &ctx);
        }
    }

    fn start_lessons(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let language = self.tr.language();
        let lessons: Vec<(String, String)> = self
            .lessons()
            .iter()
            .map(|l| {
                (
                    l.title.get(language).to_owned(),
                    l.about.get(language).to_owned(),
                )
            })
            .collect();
        if lessons.is_empty() {
            return;
        }
        Self::section(ui, palette, self.tr.tr("start-lessons"));
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for (index, (title, about)) in lessons.iter().enumerate() {
                let size = egui::vec2(220.0, 74.0);
                if card(ui, palette, size, title, about, None, None, true).clicked() {
                    chosen = Some(index);
                }
            }
        });
        if let Some(index) = chosen {
            self.start_lesson(index, false);
            self.start_closed = true;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_picture_shows_the_faces_turned_to_the_eye_inside_its_square() {
        let mut document = Document::default();
        let step = shapeit_document::commands::command(
            &document,
            "model.box",
            &serde_json::json!({"size": [30, 10, 10]}),
        )
        .unwrap();
        shapeit_document::commands::apply(&mut document, step);
        let picture = picture(&document);
        assert_eq!(picture.len(), SIDE * SIDE);
        // Three faces of a box, each lit its own way, and empty corners.
        let mut shades: Vec<i32> = picture
            .iter()
            .flatten()
            .map(|s| (s * 1000.0) as i32)
            .collect();
        let covered = shades.len();
        shades.sort_unstable();
        shades.dedup();
        assert!(shades.len() >= 2 && shades.len() <= 3, "{shades:?}");
        assert!(covered > SIDE * SIDE / 5, "{covered}");
        assert!(picture[0].is_none());
    }
}
