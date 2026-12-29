//! Plan phase 6: the parts library and the card of a part. The library is
//! a window of tiles by group with a search; a tile puts the part at the
//! origin as one step and opens its card. The card edits the part's sizes
//! in place (every change replaces the same step) and shows its
//! calculation: results with the standard they follow, and safety factors
//! that can be kept as requirements.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use serde_json::{Value, json};
use shapeit_document::StepId;
use shapeit_i18n::Localizer;
use shapeit_library::{Category, GENERATORS, Generator, Kind, Outcome};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// The library window and the open card.
#[derive(Default)]
pub struct PartsUi {
    pub open: bool,
    pub search: String,
    pub group: Option<Category>,
    pub card: Option<PartCard>,
    pub frame: Option<FrameCard>,
}

/// The card of a frame step.
pub struct FrameCard {
    pub step: StepId,
    pub section: String,
    pub rotation: String,
    pub error: Option<String>,
    /// The cut list and the step and sketch it was made from: building the
    /// bars takes a while, so it is made again only when they change.
    cut_list: Option<(CutKey, Result<Vec<shapeit_library::frames::Member>, String>)>,
}

type CutKey = (
    shapeit_document::Operation,
    Option<shapeit_document::Operation>,
);

/// The card of a part step: the text of each field.
pub struct PartCard {
    pub step: StepId,
    pub generator: &'static Generator,
    pub fields: BTreeMap<&'static str, String>,
    pub error: Option<String>,
    /// The result whose requirement was just added, for the check mark.
    pub kept: Option<&'static str>,
}

/// The card's header: a title of two lines and the standard under it.
const HEADER_HEIGHT: f32 = 56.0;

/// A one-line description of a part for its tile's tooltip.
fn about_key(id: &str) -> &'static str {
    match id {
        "bolt_socket" => "part-about-bolt-socket",
        "bolt_hex" => "part-about-bolt-hex",
        "screw_set" => "part-about-screw-set",
        "nut_hex" => "part-about-nut-hex",
        "washer" => "part-about-washer",
        "washer_spring" => "part-about-washer-spring",
        "key" => "part-about-key",
        "bearing" => "part-about-bearing",
        "shaft" => "part-about-shaft",
        "bushing" => "part-about-bushing",
        "spur_gear" => "part-about-spur-gear",
        "timing_pulley" => "part-about-timing-pulley",
        "sprocket" => "part-about-sprocket",
        "cam" => "part-about-cam",
        "spring_compression" => "part-about-spring-compression",
        "spring_extension" => "part-about-spring-extension",
        "spring_torsion" => "part-about-spring-torsion",
        "profile_bar" => "part-about-profile-bar",
        "knurl" => "part-about-knurl",
        "boss" => "part-about-boss",
        "rib" => "part-about-rib",
        "snap_hook" => "part-about-snap-hook",
        "vent" => "part-about-vent",
        _ => "part-about-lip",
    }
}

/// The word of a choice that is a word, not a size.
fn choice_key(value: &str) -> Option<&'static str> {
    Some(match value {
        "iso" => "part-choice-iso",
        "gost" => "part-choice-gost",
        "yes" => "part-choice-yes",
        "no" => "part-choice-no",
        "closed" => "part-choice-closed",
        "open" => "part-choice-open",
        "steel" => "part-choice-steel",
        "stainless" => "part-choice-stainless",
        "harmonic" => "part-choice-harmonic",
        "cycloidal" => "part-choice-cycloidal",
        "polynomial" => "part-choice-polynomial",
        "straight" => "part-choice-straight",
        "diamond" => "part-choice-diamond",
        "insert" => "part-choice-insert",
        "screw" => "part-choice-screw",
        "lip" => "part-choice-lip",
        "groove" => "part-choice-groove",
        _ => return None,
    })
}

fn material_key(name: &str) -> &'static str {
    match name {
        "steel_45" => "material-steel-45",
        "steel_40x" => "material-steel-40x",
        "steel_st3" => "material-steel-st3",
        "stainless" => "material-stainless",
        "aluminium" => "material-aluminium",
        "brass" => "material-brass",
        "pa6" => "material-pa6",
        "pom" => "material-pom",
        "abs" => "material-abs",
        "pla" => "material-pla",
        _ => "material-petg",
    }
}

/// A unit of a load or a result in the interface language.
fn unit_key(unit: &str) -> Option<&'static str> {
    Some(match unit {
        "N" => "unit-n",
        "N·m" => "unit-nm",
        "N·mm" => "unit-nmm",
        "rpm" => "unit-rpm",
        "h" => "unit-h",
        "MPa" => "unit-mpa",
        "µm" => "unit-um",
        "mm" => "unit-mm",
        "mm²" => "unit-mm2",
        "N/mm" => "unit-n-per-mm",
        "N·mm/°" => "unit-nmm-per-degree",
        "10⁶" => "unit-million-turns",
        _ => return None,
    })
}

fn unit_text(tr: &Localizer, unit: &str) -> String {
    unit_key(unit).map_or_else(|| unit.to_owned(), |k| tr.tr(k))
}

/// A section's name: "Профиль 2020", "Уголок 40×4".
fn section_text(tr: &Localizer, name: &str) -> String {
    let comma = tr.language() == shapeit_i18n::Language::Russian;
    let size = |s: &str| {
        let s = s.replace('x', "×");
        if comma { s.replace('.', ",") } else { s }
    };
    if let Some(series) = name.strip_prefix("al_") {
        return tr.tr_args("section-al", &[("size", series)]);
    }
    let (kind, dims) = name.rsplit_once('_').unwrap_or((name, ""));
    tr.tr_args(section_key(kind), &[("size", &size(dims))])
}

fn section_key(kind: &str) -> &'static str {
    match kind {
        "angle" => "section-angle",
        "tube_sq" => "section-tube-sq",
        "tube_rd" => "section-tube-rd",
        _ => "section-flat",
    }
}

/// The text of a choice in a field or a title.
pub fn choice_text(tr: &Localizer, param: &str, value: &str) -> String {
    if param.ends_with("material") && shapeit_library::standards::material_named(value).is_some() {
        return tr.tr(material_key(value));
    }
    if param == "section" {
        return section_text(tr, value);
    }
    if let Some(key) = choice_key(value) {
        return tr.tr(key);
    }
    if tr.language() == shapeit_i18n::Language::Russian {
        value.replace('.', ",")
    } else {
        value.to_owned()
    }
}

/// The name of a part step: the part and its size.
pub fn part_title(tr: &Localizer, part: &str, params: &BTreeMap<String, Value>) -> String {
    let Some(g) = shapeit_library::generator(part) else {
        return part.to_owned();
    };
    let name = tr.tr(g.label_key);
    let size = ["size", "designation", "section", "belt", "chain"]
        .iter()
        .find_map(|k| {
            let value = params
                .get(*k)
                .and_then(Value::as_str)
                .or_else(|| g.param(k).map(|p| p.default))?;
            Some(choice_text(tr, k, value))
        });
    match size {
        Some(size) => format!("{name} {size}"),
        None => name,
    }
}

fn number_text(value: f64) -> String {
    shapeit_numbers::format(value, 6, false)
}

impl PartCard {
    fn new(
        step: StepId,
        generator: &'static Generator,
        params: &BTreeMap<String, Value>,
        source: Option<&Value>,
        units: shapeit_document::Units,
    ) -> Self {
        let fields = generator
            .params
            .iter()
            .map(|p| {
                let typed = source
                    .and_then(|s| s.get(p.name))
                    .and_then(Value::as_str)
                    .filter(|t| shapeit_numbers::evaluate_plain(t).is_err());
                let given = params.get(p.name);
                let text = if let Some(expression) = typed {
                    expression.to_owned()
                } else {
                    match (p.kind, given) {
                        (Kind::Choice(_), Some(Value::String(s))) => s.clone(),
                        (Kind::Choice(_), _) => p.default.to_owned(),
                        (Kind::Length { .. }, Some(v)) => v.as_f64().map_or_else(
                            || p.default.to_owned(),
                            |mm| crate::units::length_text(mm, units),
                        ),
                        (Kind::Length { .. }, None) => p.default.parse::<f64>().map_or_else(
                            |_| p.default.to_owned(),
                            |mm| crate::units::length_text(mm, units),
                        ),
                        (_, Some(v)) => {
                            v.as_f64().map_or_else(|| p.default.to_owned(), number_text)
                        }
                        (_, None) => p.default.to_owned(),
                    }
                };
                (p.name, text)
            })
            .collect();
        Self {
            step,
            generator,
            fields,
            error: None,
            kept: None,
        }
    }

    /// The command the fields make, the part kept at `at`.
    fn command(&self, at: [f64; 3], units: shapeit_document::Units) -> (String, Value) {
        let mut args = serde_json::Map::new();
        for p in self.generator.params {
            let Some(text) = self.fields.get(p.name) else {
                continue;
            };
            let value = match p.kind {
                Kind::Choice(_) => json!(text),
                Kind::Length { .. } => crate::units::typed_length(text, units),
                _ => match shapeit_numbers::evaluate_plain(text) {
                    Ok(n) => json!(n),
                    Err(_) => json!(text.trim()),
                },
            };
            args.insert(p.name.to_owned(), value);
        }
        args.insert("at".to_owned(), json!(at));
        (format!("part.{}", self.generator.id), Value::Object(args))
    }
}

impl ShapeItApp {
    /// Puts part `id` at the origin and opens its card.
    pub(crate) fn insert_part(&mut self, id: &str) {
        if self.refuse_read_only() {
            return;
        }
        let name = format!("part.{id}");
        let command =
            match shapeit_document::commands::command(self.workspace.document(), &name, &json!({}))
            {
                Ok(c) => c,
                Err(e) => {
                    self.notices.push(e.message);
                    return;
                }
            };
        let label =
            shapeit_library::generator(id).map_or_else(String::new, |g| self.tr.tr(g.label_key));
        let name = match &command.operation {
            shapeit_document::Operation::Part { part, params, .. } => {
                part_title(&self.tr, part, params)
            }
            _ => label.clone(),
        };
        let step = self.workspace.change(&label, |d| {
            let step = shapeit_document::commands::apply(d, command);
            d.look_mut(step).name = name;
            step
        });
        self.parts.open = false;
        self.workspace.select(Some(step), false);
        self.edit_part(step);
    }

    /// Opens the card of part step `step`.
    pub(crate) fn edit_part(&mut self, step: StepId) {
        let document = self.workspace.document();
        let Some(s) = document.step(step) else {
            return;
        };
        let shapeit_document::Operation::Part { part, params, .. } = &s.operation else {
            return;
        };
        let Some(generator) = shapeit_library::generator(part) else {
            return;
        };
        let source = s.source.as_ref().map(|src| &src.args);
        self.parts.card = Some(PartCard::new(
            step,
            generator,
            params,
            source,
            document.units,
        ));
    }

    pub(crate) fn part_changed(&mut self) {
        let units = self.workspace.document().units;
        let Some(card) = &mut self.parts.card else {
            return;
        };
        let at = match self
            .workspace
            .document()
            .step(card.step)
            .map(|s| &s.operation)
        {
            Some(shapeit_document::Operation::Part { at, .. }) => *at,
            _ => {
                self.parts.card = None;
                return;
            }
        };
        let (name, args) = card.command(at, units);
        match shapeit_document::commands::command(self.workspace.document(), &name, &args) {
            Err(e) => card.error = Some(e.message),
            Ok(command) => {
                card.error = None;
                card.kept = None;
                let step = card.step;
                let title = |op: Option<&shapeit_document::Operation>| match op {
                    Some(shapeit_document::Operation::Part { part, params, .. }) => {
                        Some(part_title(&self.tr, part, params))
                    }
                    _ => None,
                };
                let before = title(self.workspace.document().step(step).map(|s| &s.operation));
                let after = title(Some(&command.operation));
                self.workspace.amend(|d| {
                    d.replace_from(step, command.operation, command.source);
                    // A name the user did not change follows the size.
                    if let (Some(before), Some(after)) = (before, after)
                        && d.looks.get(&step).is_some_and(|l| l.name == before)
                    {
                        d.look_mut(step).name = after;
                    }
                });
            }
        }
    }

    fn keep_as_requirement(&mut self, step: StepId, result: &'static str) {
        if self.refuse_read_only() {
            return;
        }
        let rule = shapeit_document::requirements::Rule::Calculation {
            step,
            result: result.to_owned(),
            limit: "1".to_owned(),
        };
        let label = self.tr.tr("parts-to-requirement");
        let added = self
            .workspace
            .change(&label, |d| d.add_requirement(rule, ""));
        match added {
            Ok(_) => {
                if let Some(card) = &mut self.parts.card {
                    card.kept = Some(result);
                }
                self.notices.push(self.tr.tr("parts-requirement-added"));
            }
            Err(e) => self.notices.push(e.to_string()),
        }
    }

    /// The library window.
    pub(crate) fn parts_window(&mut self, ctx: &egui::Context, viewport: Rect) {
        if !self.parts.open {
            return;
        }
        let palette = self.palette(ctx);
        let mut open = true;
        let mut chosen = None;
        let query = self.parts.search.trim().to_lowercase();
        crate::modal::window(ctx, self.tr.tr("parts-title"), &mut open)
            .resizable(true)
            .default_width(472.0)
            .default_height((viewport.height() - 40.0).clamp(240.0, 620.0))
            .default_pos(viewport.left_top() + vec2(12.0, 8.0))
            .show(ctx, |ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.parts.search)
                        .hint_text(self.tr.tr("parts-search-hint"))
                        .desired_width(f32::INFINITY),
                );
                let hint = self.tr.tr("parts-search-hint");
                field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &hint));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    let all = self.parts.group.is_none() && !self.blanks.mine;
                    if chip(ui, &palette, &self.tr.tr("parts-all"), all).clicked() {
                        self.parts.group = None;
                        self.blanks.mine = false;
                    }
                    for c in Category::ALL {
                        let on = self.parts.group == Some(c) && !self.blanks.mine;
                        if chip(ui, &palette, &self.tr.tr(c.label_key()), on).clicked() {
                            self.parts.group = if on { None } else { Some(c) };
                            self.blanks.mine = false;
                        }
                    }
                    let mine = self.blanks.mine;
                    if chip(
                        ui,
                        &palette,
                        &format!("• {}", self.tr.tr("parts-mine")),
                        mine,
                    )
                    .clicked()
                    {
                        self.blanks.mine = !mine;
                    }
                });
                ui.add_space(8.0);
                if self.blanks.mine {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.blank_tiles(ui, &palette, &query));
                    return;
                }
                let shown: Vec<&'static Generator> = GENERATORS
                    .iter()
                    .filter(|g| self.parts.group.is_none_or(|c| g.category == c))
                    .filter(|g| query.is_empty() || matches(&self.tr, g, &query))
                    .collect();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if shown.is_empty() {
                            ui.label(
                                RichText::new(self.tr.tr("parts-empty")).color(palette.text_muted),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            for g in shown {
                                if tile(ui, &palette, &self.tr, g).clicked() {
                                    chosen = Some(g.id);
                                }
                            }
                        });
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(self.tr.tr("parts-hint"))
                        .small()
                        .color(palette.text_muted),
                );
            });
        if !open {
            self.parts.open = false;
        }
        if let Some(id) = chosen {
            self.insert_part(id);
        }
    }

    /// The card of the part being edited, at the top right of the view.
    pub(crate) fn part_card(&mut self, ctx: &egui::Context, viewport: Rect) {
        let Some(card) = &self.parts.card else {
            return;
        };
        let step = card.step;
        let document = self.workspace.document();
        let Some(shapeit_document::Operation::Part { part, params, .. }) =
            document.step(step).map(|s| s.operation.clone())
        else {
            self.parts.card = None;
            return;
        };
        let units = document.units;
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let generator = card.generator;
        let built_error = self
            .workspace
            .built
            .errors
            .iter()
            .find(|(id, _)| *id == step)
            .map(|(_, e)| {
                let why = crate::part_errors::explain(tr, Some(generator), &e.detail);
                format!("{} {why}", tr.tr(e.kind.message_key()))
            });
        let outcomes = generator.calculate(&params);
        let title = part_title(tr, &part, &params);
        let mut changed = false;
        let mut done = false;
        let mut keep = None;
        let Some(card) = &mut self.parts.card else {
            return;
        };
        let width = 312.0;
        egui::Area::new(egui::Id::unique("part-card"))
            .fixed_pos(crate::islands::card_corner(ctx, viewport, width))
            // Below the lists its fields open.
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                            part_icon(ui.painter(), rect, generator.id, &palette);
                            ui.vertical(|ui| {
                                // The fields below must not move when a
                                // longer size wraps the title.
                                ui.set_min_height(HEADER_HEIGHT);
                                ui.label(RichText::new(&title).strong().size(15.0));
                                if !generator.standard.is_empty() {
                                    ui.label(
                                        RichText::new(generator.standard)
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                }
                            });
                        });
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .max_height((viewport.height() - 120.0).max(160.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                section(ui, &palette, &tr.tr("parts-dimensions"));
                                changed |= fields(ui, tr, &palette, card, units, false);
                                if generator.has_calculation() {
                                    ui.add_space(8.0);
                                    section(ui, &palette, &tr.tr("parts-calculation"));
                                    changed |= fields(ui, tr, &palette, card, units, true);
                                    ui.add_space(6.0);
                                    match &outcomes {
                                        Some(Ok(list)) => {
                                            keep = results(ui, tr, &palette, list, card.kept);
                                        }
                                        Some(Err(e)) => {
                                            ui.colored_label(palette.warning, &e.detail);
                                        }
                                        None => {}
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(tr.tr("calc-note"))
                                            .small()
                                            .italics()
                                            .color(palette.text_muted),
                                    );
                                }
                            });
                        let refused = card
                            .error
                            .as_ref()
                            .map(|e| crate::part_errors::explain(tr, Some(generator), e));
                        if let Some(error) = refused.as_ref().or(built_error.as_ref()) {
                            ui.add_space(4.0);
                            ui.colored_label(palette.danger, error);
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let button = egui::Button::new(
                                RichText::new(tr.tr("parts-done")).color(palette.on_accent),
                            )
                            .fill(palette.accent)
                            .corner_radius(6.0);
                            if ui.add(button).clicked() {
                                done = true;
                            }
                        });
                    });
            });
        if changed {
            self.part_changed();
        }
        if let Some(result) = keep {
            self.keep_as_requirement(step, result);
        }
        if done {
            self.parts.card = None;
        }
    }
}

impl ShapeItApp {
    /// Puts a frame on the selected sketch in space, or the last one.
    pub(crate) fn start_frame(&mut self) {
        if self.refuse_read_only() {
            return;
        }
        let document = self.workspace.document();
        let is_space = |id: &StepId| {
            matches!(
                document.step(*id).map(|s| &s.operation),
                Some(shapeit_document::Operation::SpaceSketch { .. })
            )
        };
        let sketch = self
            .workspace
            .selection
            .iter()
            .copied()
            .find(is_space)
            .or_else(|| {
                document
                    .steps
                    .iter()
                    .rev()
                    .map(|s| s.id)
                    .find(|id| is_space(id))
            });
        let Some(sketch) = sketch else {
            self.notices.push(self.tr.tr("frame-needs-sketch"));
            return;
        };
        let args = json!({ "sketch": sketch.0, "section": "al_2020" });
        let command = match shapeit_document::commands::command(document, "model.frame", &args) {
            Ok(c) => c,
            Err(e) => {
                self.notices.push(e.message);
                return;
            }
        };
        let label = self.tr.tr("cmd-frame");
        let name = format!(
            "{} {}",
            self.tr.tr("tb-bars"),
            choice_text(&self.tr, "section", "al_2020")
        );
        let step = self.workspace.change(&label, |d| {
            let step = shapeit_document::commands::apply(d, command);
            d.look_mut(step).name = name;
            step
        });
        self.workspace.select(Some(step), false);
        self.edit_frame(step);
    }

    pub(crate) fn edit_frame(&mut self, step: StepId) {
        if let Some(shapeit_document::Operation::Frame {
            section, rotation, ..
        }) = self.workspace.document().step(step).map(|s| &s.operation)
        {
            self.parts.frame = Some(FrameCard {
                step,
                section: section.clone(),
                rotation: number_text(*rotation),
                error: None,
                cut_list: None,
            });
        }
    }

    pub(crate) fn frame_changed(&mut self) {
        let Some(card) = &mut self.parts.frame else {
            return;
        };
        let Some(shapeit_document::Operation::Frame { sketch, .. }) = self
            .workspace
            .document()
            .step(card.step)
            .map(|s| s.operation.clone())
        else {
            self.parts.frame = None;
            return;
        };
        let rotation = match shapeit_numbers::evaluate_plain(&card.rotation) {
            Ok(r) => json!(r),
            Err(_) => json!(card.rotation.trim()),
        };
        let args = json!({ "sketch": sketch.0, "section": card.section, "rotation": rotation });
        match shapeit_document::commands::command(self.workspace.document(), "model.frame", &args) {
            Err(e) => card.error = Some(e.message),
            Ok(command) => {
                card.error = None;
                let step = card.step;
                let name = |op: &shapeit_document::Operation| match op {
                    shapeit_document::Operation::Frame { section, .. } => Some(format!(
                        "{} {}",
                        self.tr.tr("tb-bars"),
                        choice_text(&self.tr, "section", section)
                    )),
                    _ => None,
                };
                let before = self
                    .workspace
                    .document()
                    .step(step)
                    .and_then(|s| name(&s.operation));
                let after = name(&command.operation);
                self.workspace.amend(|d| {
                    d.replace_from(step, command.operation, command.source);
                    if let (Some(before), Some(after)) = (before, after)
                        && d.looks.get(&step).is_some_and(|l| l.name == before)
                    {
                        d.look_mut(step).name = after;
                    }
                });
            }
        }
    }

    /// The card of the frame being edited, with its cut list.
    pub(crate) fn frame_card(&mut self, ctx: &egui::Context, viewport: Rect) {
        let Some(card) = &self.parts.frame else {
            return;
        };
        let step = card.step;
        let document = self.workspace.document();
        let Some(operation) = document.step(step).map(|s| s.operation.clone()) else {
            self.parts.frame = None;
            return;
        };
        let sketch = match &operation {
            shapeit_document::Operation::Frame { sketch, .. } => {
                document.step(*sketch).map(|s| s.operation.clone())
            }
            _ => None,
        };
        let key = (operation, sketch);
        let fresh = card.cut_list.as_ref().is_some_and(|(k, _)| *k == key);
        let cut_list = if fresh {
            card.cut_list.as_ref().map(|(_, c)| c.clone())
        } else {
            None
        }
        .unwrap_or_else(|| shapeit_document::parts::cut_list(document, step));
        if let Some(card) = &mut self.parts.frame {
            card.cut_list = Some((key, cut_list.clone()));
        }
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let comma = tr.language() == shapeit_i18n::Language::Russian;
        let units = self.workspace.document().units;
        let unit = crate::units::unit_name(tr, units);
        let mut changed = false;
        let mut done = false;
        let Some(card) = &mut self.parts.frame else {
            return;
        };
        let width = 312.0;
        egui::Area::new(egui::Id::unique("frame-card"))
            .fixed_pos(crate::islands::card_corner(ctx, viewport, width))
            // Below the lists its fields open.
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                            part_icon(ui.painter(), rect, "profile_bar", &palette);
                            ui.label(RichText::new(tr.tr("cmd-frame")).strong().size(15.0));
                        });
                        ui.add_space(6.0);
                        egui::Grid::new("frame-fields")
                            .num_columns(2)
                            .spacing(vec2(8.0, 6.0))
                            .show(ui, |ui| {
                                let label = ui.label(
                                    RichText::new(tr.tr("part-section")).color(palette.text_muted),
                                );
                                let before = card.section.clone();
                                egui::ComboBox::from_id_salt("frame-section")
                                    .width(170.0)
                                    .selected_text(choice_text(tr, "section", &card.section))
                                    .show_ui(ui, |ui| {
                                        for s in shapeit_library::standards::SECTIONS {
                                            ui.selectable_value(
                                                &mut card.section,
                                                (*s).to_owned(),
                                                choice_text(tr, "section", s),
                                            );
                                        }
                                    })
                                    .response
                                    .labelled_by(label.id);
                                changed |= card.section != before;
                                ui.end_row();
                                let label = ui.label(
                                    RichText::new(tr.tr("frame-rotation"))
                                        .color(palette.text_muted),
                                );
                                let before = card.rotation.clone();
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut card.rotation)
                                            .desired_width(80.0),
                                    )
                                    .labelled_by(label.id);
                                    ui.label(RichText::new("°").color(palette.text_muted));
                                });
                                changed |= card.rotation != before
                                    && shapeit_numbers::evaluate_plain(&card.rotation).is_ok();
                                ui.end_row();
                            });
                        ui.add_space(8.0);
                        section(ui, &palette, &tr.tr("frame-cut-list"));
                        match &cut_list {
                            Ok(members) => {
                                cut_table(ui, tr, &palette, members, units, &unit, comma)
                            }
                            Err(e) => {
                                ui.colored_label(palette.warning, e);
                            }
                        }
                        if let Some(error) = &card.error {
                            let error = crate::part_errors::explain(tr, None, error);
                            ui.colored_label(palette.danger, error);
                        }
                        ui.add_space(8.0);
                        let button = egui::Button::new(
                            RichText::new(tr.tr("parts-done")).color(palette.on_accent),
                        )
                        .fill(palette.accent)
                        .corner_radius(6.0);
                        if ui.add(button).clicked() {
                            done = true;
                        }
                    });
            });
        if changed {
            self.frame_changed();
        }
        if done {
            self.parts.frame = None;
        }
    }
}

/// The cut list: equal bars counted together, with the total length.
fn cut_table(
    ui: &mut egui::Ui,
    tr: &Localizer,
    palette: &Palette,
    members: &[shapeit_library::frames::Member],
    units: shapeit_document::Units,
    unit: &str,
    comma: bool,
) {
    let mut rows: Vec<(f64, [f64; 2], usize)> = Vec::new();
    for m in members {
        let mut cuts = m.cuts;
        cuts.sort_by(f64::total_cmp);
        match rows.iter_mut().find(|r| {
            (r.0 - m.length).abs() < 0.05
                && (r.1[0] - cuts[0]).abs() < 0.05
                && (r.1[1] - cuts[1]).abs() < 0.05
        }) {
            Some(r) => r.2 += 1,
            None => rows.push((m.length, cuts, 1)),
        }
    }
    let length = |mm: f64| shapeit_numbers::format(mm / units.millimetres(), 1, comma);
    let angle = |d: f64| shapeit_numbers::format(d, 1, comma);
    egui::Grid::new("frame-cuts")
        .num_columns(3)
        .striped(true)
        .spacing(vec2(12.0, 4.0))
        .show(ui, |ui| {
            for head in [
                tr.tr("frame-count"),
                tr.tr("frame-length"),
                tr.tr("frame-cuts"),
            ] {
                ui.label(RichText::new(head).small().color(palette.text_muted));
            }
            ui.end_row();
            for (l, cuts, n) in &rows {
                ui.label(format!("{n} ×"));
                ui.label(RichText::new(format!("{} {unit}", length(*l))).strong());
                ui.label(format!("{}° / {}°", angle(cuts[0]), angle(cuts[1])));
                ui.end_row();
            }
        });
    let total: f64 = members.iter().map(|m| m.length).sum();
    ui.label(
        RichText::new(tr.tr_args(
            "frame-total",
            &[("length", &format!("{} {unit}", length(total)))],
        ))
        .small()
        .color(palette.text_muted),
    );
}

/// Whether a part matches the search: its name, group, standard, sizes.
pub(crate) fn matches(tr: &Localizer, g: &Generator, query: &str) -> bool {
    let mut text = format!(
        "{} {} {} {} {}",
        tr.tr(g.label_key),
        tr.tr(g.category.label_key()),
        g.standard,
        g.id,
        tr.tr(about_key(g.id))
    );
    for p in g.params {
        if let Kind::Choice(options) = p.kind
            && matches!(
                p.name,
                "size" | "designation" | "belt" | "chain" | "section"
            )
        {
            for o in options {
                text.push(' ');
                text.push_str(o);
            }
        }
    }
    let text = text.to_lowercase();
    query.split_whitespace().all(|word| text.contains(word))
}

fn chip(ui: &mut egui::Ui, palette: &Palette, text: &str, on: bool) -> egui::Response {
    let (fill, color, stroke) = if on {
        (palette.accent, palette.on_accent, palette.accent)
    } else {
        (palette.surface, palette.text, palette.border)
    };
    let button = egui::Button::new(RichText::new(text).color(color).size(12.5))
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(12.0)
        .min_size(vec2(0.0, 24.0));
    let response = ui.add(button);
    let name = text.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &name));
    response
}

/// One tile of the library: the part's picture, name and standard.
fn tile(ui: &mut egui::Ui, palette: &Palette, tr: &Localizer, g: &Generator) -> egui::Response {
    let size = vec2(140.0, 136.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = tr.tr(g.label_key);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let hovered = response.hovered() || response.has_focus();
    let painter = ui.painter_at(rect);
    painter.rect(
        rect.shrink(0.5),
        10.0,
        if hovered {
            palette.surface_raised
        } else {
            palette.surface
        },
        Stroke::new(
            if hovered { 1.5 } else { 1.0 },
            if hovered {
                palette.accent
            } else {
                palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    let icon = Rect::from_center_size(pos2(rect.center().x, rect.top() + 36.0), vec2(56.0, 44.0));
    part_icon(&painter, icon, g.id, palette);
    let text_rect = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top() + 64.0),
        pos2(rect.right() - 8.0, rect.bottom() - 6.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
    child.vertical_centered(|ui| {
        ui.label(RichText::new(&name).strong().size(12.5).color(palette.text));
        if !g.standard.is_empty() {
            let short = g.standard.split(" / ").next().unwrap_or(g.standard);
            ui.label(RichText::new(short).size(10.5).color(palette.text_muted));
        }
    });
    response.on_hover_text(tr.tr(about_key(g.id)))
}

fn section(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .small()
            .strong()
            .color(palette.text_muted),
    );
    ui.add_space(2.0);
}

/// The fields of the shape (`loads` false) or of the calculation's inputs;
/// whether one changed.
fn fields(
    ui: &mut egui::Ui,
    tr: &Localizer,
    palette: &Palette,
    card: &mut PartCard,
    units: shapeit_document::Units,
    loads: bool,
) -> bool {
    let mut changed = false;
    let generator = card.generator;
    egui::Grid::new(("part-fields", loads))
        .num_columns(2)
        .spacing(vec2(8.0, 6.0))
        .min_col_width(96.0)
        .show(ui, |ui| {
            for p in generator.params {
                let is_input = p.is_load()
                    || (matches!(p.kind, Kind::Choice(_) | Kind::Count { .. })
                        && is_calculation_choice(p.name));
                if is_input != loads {
                    continue;
                }
                let label = ui.label(RichText::new(tr.tr(p.label_key)).color(palette.text_muted));
                let Some(text) = card.fields.get_mut(p.name) else {
                    ui.end_row();
                    continue;
                };
                match p.kind {
                    Kind::Choice(options) => {
                        let before = text.clone();
                        egui::ComboBox::from_id_salt(("part-choice", p.name))
                            .width(150.0)
                            .selected_text(choice_text(tr, p.name, text))
                            .show_ui(ui, |ui| {
                                for o in options {
                                    ui.selectable_value(
                                        text,
                                        (*o).to_owned(),
                                        choice_text(tr, p.name, o),
                                    );
                                }
                            })
                            .response
                            .labelled_by(label.id);
                        changed |= *text != before;
                    }
                    _ => {
                        let unit = match p.kind {
                            Kind::Length { .. } => crate::units::unit_name(tr, units),
                            Kind::Angle { .. } => "°".to_owned(),
                            Kind::Load { unit, .. } => unit_text(tr, unit),
                            _ => String::new(),
                        };
                        let before = text.clone();
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(text).desired_width(96.0))
                                .labelled_by(label.id);
                            if !unit.is_empty() {
                                ui.label(RichText::new(unit).color(palette.text_muted));
                            }
                        });
                        changed |= *text != before && !text.trim().is_empty();
                    }
                }
                ui.end_row();
            }
        });
    changed
}

/// Choices that only feed the calculation: property class, materials, the
/// mating part.
fn is_calculation_choice(name: &str) -> bool {
    matches!(
        name,
        "class" | "plate_material" | "hub_material" | "shaft_material" | "material" | "mating"
    )
}

/// The results; a safety factor can be kept as a requirement. Returns the
/// result to keep, when its button was pressed.
fn results(
    ui: &mut egui::Ui,
    tr: &Localizer,
    palette: &Palette,
    list: &[Outcome],
    kept: Option<&'static str>,
) -> Option<&'static str> {
    let comma = tr.language() == shapeit_i18n::Language::Russian;
    let mut keep = None;
    for o in list {
        crate::sidebar::card(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr.tr(o.label_key)).color(palette.text));
                    ui.label(
                        RichText::new(o.standard)
                            .size(10.5)
                            .color(palette.text_muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if o.safety {
                        let ok = o.value >= 1.0;
                        let (mark, color) = if ok {
                            ("√", palette.success)
                        } else {
                            ("×", palette.danger)
                        };
                        let text = format!("{mark} {}", shapeit_numbers::format(o.value, 2, comma));
                        ui.label(RichText::new(text).strong().color(color))
                            .on_hover_text(if ok {
                                tr.tr("parts-safety-ok")
                            } else {
                                tr.tr("parts-safety-low")
                            });
                    } else {
                        let value = significant(o.value, comma);
                        let unit = unit_text(tr, o.unit);
                        ui.label(
                            RichText::new(format!("{value} {unit}"))
                                .strong()
                                .color(palette.text),
                        );
                    }
                });
            });
            if o.safety {
                if kept == Some(o.name) {
                    ui.label(
                        RichText::new(tr.tr("parts-requirement-added"))
                            .small()
                            .color(palette.success),
                    );
                } else if ui
                    .add(
                        egui::Button::new(
                            RichText::new(tr.tr("parts-to-requirement"))
                                .small()
                                .color(palette.accent),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    keep = Some(o.name);
                }
            }
        });
        ui.add_space(4.0);
    }
    keep
}

/// A number to three significant digits, without a run of zeros after the
/// separator.
fn significant(value: f64, comma: bool) -> String {
    let magnitude = value.abs();
    let decimals = if magnitude >= 100.0 || magnitude == 0.0 {
        0
    } else if magnitude >= 10.0 {
        1
    } else if magnitude >= 1.0 {
        2
    } else {
        3
    };
    let text = if magnitude >= 1.0e7 {
        format!("{value:.2e}")
    } else {
        shapeit_numbers::format(value, decimals, false)
    };
    let text = if comma { text.replace('.', ",") } else { text };
    group_thousands(&text)
}

/// "16401" as "16 401": a thin space between groups of three digits.
fn group_thousands(text: &str) -> String {
    let (sign, rest) = text.strip_prefix('-').map_or(("", text), |r| ("-", r));
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if digits <= 4 || rest.contains('e') {
        return text.to_owned();
    }
    let (whole, tail) = rest.split_at(digits);
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (digits - i) % 3 == 0 {
            grouped.push('\u{2009}');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped}{tail}")
}

/// The picture of a part, drawn from the palette in `rect`.
pub fn part_icon(p: &egui::Painter, rect: Rect, id: &str, palette: &Palette) {
    let side = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    let s = Stroke::new(1.4, palette.text);
    let thin = Stroke::new(1.0, palette.text_muted);
    let fill = palette.accent.gamma_multiply(0.35);
    let ground = palette.surface;
    let poly = |points: &[(f32, f32)], fill: Color32| {
        p.add(egui::Shape::convex_polygon(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            fill,
            s,
        ));
    };
    let path = |points: &[(f32, f32)], stroke: Stroke| {
        p.add(egui::Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let circle = |x: f32, y: f32, radius: f32, fill: Color32, stroke: Stroke| {
        p.circle(at(x, y), radius * r.width(), fill, stroke);
    };
    let rect_at = |x0: f32, y0: f32, x1: f32, y1: f32, fill: Color32| {
        p.rect(
            Rect::from_min_max(at(x0, y0), at(x1, y1)),
            1.5,
            fill,
            s,
            egui::StrokeKind::Middle,
        );
    };
    let ring = |n: usize, cx: f32, cy: f32, radius: f32, phase: f32| -> Vec<(f32, f32)> {
        (0..n)
            .map(|k| {
                let a = phase + TAU * k as f32 / n as f32;
                (cx + radius * a.cos(), cy + radius * a.sin())
            })
            .collect()
    };
    let star = |teeth: usize, outer: f32, inner: f32| -> Vec<Pos2> {
        (0..teeth * 4)
            .map(|k| {
                let a = TAU * k as f32 / (teeth * 4) as f32;
                let radius = if k % 4 < 2 { outer } else { inner };
                at(0.5 + radius * a.cos(), 0.5 + radius * a.sin())
            })
            .collect()
    };
    match id {
        "bolt_socket" => {
            rect_at(0.3, 0.06, 0.7, 0.32, fill);
            rect_at(0.4, 0.32, 0.6, 0.94, fill);
            for k in 0..5 {
                let y = 0.44 + 0.1 * k as f32;
                path(&[(0.4, y), (0.6, y + 0.05)], thin);
            }
            path(
                &[(0.45, 0.06), (0.45, 0.16), (0.55, 0.16), (0.55, 0.06)],
                thin,
            );
        }
        "bolt_hex" => {
            rect_at(0.26, 0.06, 0.74, 0.28, fill);
            path(&[(0.42, 0.06), (0.42, 0.28)], thin);
            path(&[(0.58, 0.06), (0.58, 0.28)], thin);
            rect_at(0.4, 0.28, 0.6, 0.94, fill);
            for k in 0..5 {
                let y = 0.44 + 0.1 * k as f32;
                path(&[(0.4, y), (0.6, y + 0.05)], thin);
            }
        }
        "screw_set" => {
            rect_at(0.36, 0.08, 0.64, 0.84, fill);
            poly(
                &[(0.36, 0.84), (0.64, 0.84), (0.58, 0.92), (0.42, 0.92)],
                fill,
            );
            for k in 0..6 {
                let y = 0.3 + 0.09 * k as f32;
                path(&[(0.36, y), (0.64, y + 0.05)], thin);
            }
            path(
                &[(0.44, 0.08), (0.44, 0.24), (0.56, 0.24), (0.56, 0.08)],
                thin,
            );
        }
        "nut_hex" => {
            poly(&ring(6, 0.5, 0.5, 0.42, 0.0), fill);
            circle(0.5, 0.5, 0.18, ground, s);
            circle(0.5, 0.5, 0.24, palette.surface.gamma_multiply(0.0), thin);
        }
        "washer" => {
            circle(0.5, 0.5, 0.42, fill, s);
            circle(0.5, 0.5, 0.2, ground, s);
        }
        "washer_spring" => {
            circle(0.5, 0.5, 0.42, fill, s);
            circle(0.5, 0.5, 0.24, ground, s);
            // The split, cut across the ring.
            path(
                &[(0.52, 0.04), (0.46, 0.3)],
                Stroke::new(s.width * 2.5, ground),
            );
            path(&[(0.45, 0.06), (0.39, 0.3)], s);
            path(&[(0.6, 0.08), (0.54, 0.3)], s);
        }
        "key" => {
            p.rect(
                Rect::from_min_max(at(0.08, 0.34), at(0.92, 0.66)),
                0.16 * r.width(),
                fill,
                s,
                egui::StrokeKind::Middle,
            );
        }
        "bearing" => {
            circle(0.5, 0.5, 0.44, fill, s);
            circle(0.5, 0.5, 0.33, ground, thin);
            for (x, y) in ring(8, 0.5, 0.5, 0.275, PI / 8.0) {
                circle(x, y, 0.045, palette.text_muted, Stroke::NONE);
            }
            circle(0.5, 0.5, 0.22, fill, s);
            circle(0.5, 0.5, 0.12, ground, s);
        }
        "shaft" => {
            p.rect(
                Rect::from_min_max(at(0.04, 0.38), at(0.96, 0.62)),
                3.0,
                fill,
                s,
                egui::StrokeKind::Middle,
            );
            path(&[(0.5, 0.3), (0.5, 0.7)], thin);
            path(&[(0.08, 0.5), (0.92, 0.5)], thin);
        }
        "bushing" => {
            rect_at(0.18, 0.2, 0.82, 0.8, fill);
            p.rect(
                Rect::from_min_max(at(0.18, 0.36), at(0.82, 0.64)),
                0.0,
                ground,
                thin,
                egui::StrokeKind::Middle,
            );
        }
        "spur_gear" => {
            p.add(egui::Shape::closed_line(star(12, 0.46, 0.36), s));
            p.circle(at(0.5, 0.5), 0.36 * r.width(), fill, Stroke::NONE);
            p.add(egui::Shape::closed_line(star(12, 0.46, 0.36), s));
            circle(0.5, 0.5, 0.12, ground, s);
        }
        "timing_pulley" => {
            circle(0.5, 0.5, 0.36, fill, s);
            for (x, y) in ring(16, 0.5, 0.5, 0.36, 0.0) {
                circle(x, y, 0.03, ground, Stroke::NONE);
            }
            circle(0.5, 0.5, 0.44, palette.surface.gamma_multiply(0.0), thin);
            circle(0.5, 0.5, 0.1, ground, s);
        }
        "sprocket" => {
            p.add(egui::Shape::closed_line(star(10, 0.46, 0.32), s));
            p.circle(at(0.5, 0.5), 0.32 * r.width(), fill, Stroke::NONE);
            for (x, y) in ring(10, 0.5, 0.5, 0.39, PI / 10.0 * 3.0) {
                circle(x, y, 0.05, ground, Stroke::NONE);
            }
            p.add(egui::Shape::closed_line(star(10, 0.46, 0.32), s));
            circle(0.5, 0.5, 0.12, ground, s);
        }
        "cam" => {
            let points: Vec<Pos2> = (0..48)
                .map(|k| {
                    let a = TAU * k as f32 / 48.0;
                    let lift = 0.5 * (1.0 - (a - PI / 2.0).cos()).max(0.0) * 0.12;
                    let radius = 0.3 + lift;
                    at(0.5 + radius * a.cos(), 0.55 - radius * a.sin())
                })
                .collect();
            p.add(egui::Shape::convex_polygon(points, fill, s));
            circle(0.5, 0.55, 0.08, ground, s);
            circle(0.5, 0.08, 0.06, palette.surface.gamma_multiply(0.0), thin);
        }
        "spring_compression" | "spring_extension" => {
            let top = if id == "spring_extension" { 0.18 } else { 0.08 };
            let bottom = 1.0 - top;
            let turns = 6;
            let mut points = Vec::new();
            for k in 0..=turns * 2 {
                let y = top + (bottom - top) * k as f32 / (turns * 2) as f32;
                let x = if k % 2 == 0 { 0.26 } else { 0.74 };
                points.push((x, y));
            }
            path(&points, Stroke::new(2.0, palette.accent));
            if id == "spring_extension" {
                circle(0.5, 0.1, 0.08, palette.surface.gamma_multiply(0.0), s);
                circle(0.5, 0.9, 0.08, palette.surface.gamma_multiply(0.0), s);
            } else {
                path(&[(0.2, top), (0.8, top)], s);
                path(&[(0.2, bottom), (0.8, bottom)], s);
            }
        }
        "spring_torsion" => {
            for k in 0..4 {
                let x = 0.32 + 0.12 * k as f32;
                p.circle(
                    at(x, 0.5),
                    0.16 * r.width(),
                    palette.surface.gamma_multiply(0.0),
                    Stroke::new(2.0, palette.accent),
                );
            }
            path(&[(0.2, 0.62), (0.04, 0.94)], s);
            path(&[(0.8, 0.38), (0.96, 0.06)], s);
        }
        "profile_bar" => {
            rect_at(0.12, 0.12, 0.88, 0.88, fill);
            for (x0, y0, x1, y1) in [
                (0.42, 0.12, 0.58, 0.3),
                (0.42, 0.7, 0.58, 0.88),
                (0.12, 0.42, 0.3, 0.58),
                (0.7, 0.42, 0.88, 0.58),
            ] {
                p.rect(
                    Rect::from_min_max(at(x0, y0), at(x1, y1)),
                    0.0,
                    ground,
                    thin,
                    egui::StrokeKind::Middle,
                );
            }
            circle(0.5, 0.5, 0.07, ground, s);
        }
        "knurl" => {
            rect_at(0.16, 0.14, 0.84, 0.86, fill);
            for k in -3..=3 {
                let x = 0.5 + 0.14 * k as f32;
                path(&[(x - 0.12, 0.14), (x + 0.12, 0.86)], thin);
                path(&[(x + 0.12, 0.14), (x - 0.12, 0.86)], thin);
            }
            rect_at(0.16, 0.14, 0.84, 0.86, palette.surface.gamma_multiply(0.0));
        }
        "boss" => {
            rect_at(0.06, 0.78, 0.94, 0.94, fill);
            poly(
                &[(0.3, 0.78), (0.33, 0.12), (0.67, 0.12), (0.7, 0.78)],
                fill,
            );
            p.rect(
                Rect::from_min_max(at(0.43, 0.12), at(0.57, 0.6)),
                0.0,
                ground,
                thin,
                egui::StrokeKind::Middle,
            );
        }
        "rib" => {
            rect_at(0.06, 0.78, 0.94, 0.94, fill);
            poly(
                &[(0.4, 0.78), (0.45, 0.14), (0.55, 0.14), (0.6, 0.78)],
                fill,
            );
            path(&[(0.1, 0.5), (0.36, 0.5)], thin);
        }
        "snap_hook" => {
            rect_at(0.06, 0.82, 0.94, 0.94, fill);
            poly(
                &[(0.38, 0.82), (0.38, 0.12), (0.52, 0.12), (0.52, 0.82)],
                fill,
            );
            poly(&[(0.52, 0.12), (0.52, 0.42), (0.72, 0.42)], fill);
        }
        "vent" => {
            rect_at(0.08, 0.14, 0.92, 0.86, fill);
            for k in 0..4 {
                let y = 0.26 + 0.16 * k as f32;
                p.rect(
                    Rect::from_min_max(at(0.2, y), at(0.8, y + 0.07)),
                    0.035 * r.width(),
                    ground,
                    thin,
                    egui::StrokeKind::Middle,
                );
            }
        }
        _ => {
            rect_at(0.06, 0.5, 0.94, 0.9, fill);
            rect_at(0.18, 0.3, 0.46, 0.5, fill);
            rect_at(0.54, 0.3, 0.82, 0.5, fill);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn every_part_has_a_tooltip_and_its_choices_have_words() {
        for g in GENERATORS {
            assert_ne!(about_key(g.id), "", "{}", g.id);
            for p in g.params {
                if let Kind::Choice(options) = p.kind {
                    for o in options {
                        let sized = o.chars().next().is_some_and(|c| c.is_ascii_digit())
                            || o.starts_with('M')
                            || matches!(
                                p.name,
                                "belt" | "chain" | "designation" | "section" | "class" | "pitch"
                            )
                            || p.name.ends_with("material");
                        assert!(
                            sized || choice_key(o).is_some(),
                            "{}.{} = {o} has no word",
                            g.id,
                            p.name
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn numbers_keep_three_significant_digits() {
        assert_eq!(significant(31.83, true), "31,8");
        assert_eq!(significant(1.4286, false), "1.43");
        assert_eq!(significant(2460.4, false), "2460");
        assert_eq!(significant(16401.2, true), "16\u{2009}401");
        assert_eq!(significant(-1234567.0, false), "-1\u{2009}234\u{2009}567");
        assert_eq!(significant(0.0, false), "0");
    }
}
