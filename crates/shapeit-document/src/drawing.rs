//! The model as the drawing takes it (plan phase 11).

use shapeit_core::profile::Segment;
use shapeit_drawing::{
    FlatView, Form, Layer, MarkKind, PartRow, Sheet, Solid, Spec, compose_full, compose_with,
};

use crate::model::Document;
use crate::regen::Bodies;

/// Tolerance of the mesh the views are made from, mm.
const TOLERANCE: f64 = 0.02;

pub fn solids(bodies: &Bodies) -> Vec<Solid> {
    let wide = |p: [f32; 3]| p.map(f64::from);
    bodies
        .values()
        .map(|body| {
            let mesh = body.mesh(TOLERANCE);
            Solid {
                points: mesh.positions.iter().map(|p| wide(*p)).collect(),
                triangles: mesh.indices.as_chunks::<3>().0.to_vec(),
                edges: mesh
                    .edges
                    .iter()
                    .map(|e| e.iter().map(|p| wide(*p)).collect())
                    .collect(),
            }
        })
        .collect()
}

/// The flat pattern of the first sheet-metal body that unfolds.
fn flat_view(document: &Document, bodies: &Bodies) -> Option<FlatView> {
    let (_, flat, _) = bodies
        .keys()
        .find_map(|id| crate::sheet::flat_of(document, *id).ok())?;
    let mut out = FlatView::default();
    let points = |s: &Segment| -> Vec<[f64; 2]> {
        match *s {
            Segment::Line { a, b } => vec![a, b],
            Segment::Arc {
                center,
                radius,
                start,
                sweep,
            } => (0..=24)
                .map(|i| {
                    let t = start + sweep * f64::from(i) / 24.0;
                    [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
                })
                .collect(),
        }
    };
    for segment in flat.outline.iter().chain(flat.cuts.iter().flatten()) {
        for pair in points(segment).windows(2) {
            out.lines.push((Layer::Visible, [pair[0], pair[1]]));
        }
    }
    for (a, b, _) in &flat.bend_lines {
        out.lines.push((Layer::Centre, [*a, *b]));
    }
    for row in &flat.table {
        let number = |v: f64| format!("{}", (v * 100.0).round() / 100.0).replace('.', ",");
        out.table.push([
            row.number.to_string(),
            format!("{}°", number(row.angle)),
            number(row.radius),
            if row.up { "вверх" } else { "вниз" }.to_owned(),
        ]);
    }
    Some(out)
}

/// What the material column says.
fn material_text(document: &Document, body: crate::model::StepId) -> String {
    let material = document.material_of(body);
    if !material.name.is_empty() {
        material.name.clone()
    } else if material.id == shapeit_materials::DEFAULT {
        "—".to_owned()
    } else {
        material.id.clone()
    }
}

/// The material as `names` calls it, or as the document does.
fn named_material(document: &Document, body: crate::model::StepId, names: &Names<'_>) -> String {
    let named = (names.material)(body);
    if named.is_empty() {
        material_text(document, body)
    } else {
        named
    }
}

/// The annotations of the model (PMI, plan Д-28): where each stands and
/// what it says, for views in three dimensions.
pub fn pmi(document: &Document) -> Vec<([f64; 3], String)> {
    let Some(spec) = &document.drawing else {
        return Vec::new();
    };
    let number = |v: f64| format!("{}", (v * 100.0).round() / 100.0);
    let mut out: Vec<([f64; 3], String)> =
        spec.notes.iter().map(|n| (n.at, n.text.clone())).collect();
    out.extend(spec.marks.iter().map(|mark| {
        let text = match &mark.what {
            MarkKind::Text { text } => text.clone(),
            MarkKind::Thread { size } => size.clone(),
            MarkKind::Weld { leg, around } => {
                format!("△ {}{}", number(*leg), if *around { " ○" } else { "" })
            }
            MarkKind::Roughness { ra } => format!("Ra {}", number(*ra)),
            MarkKind::Datum { letter } => format!("[{letter}]"),
            MarkKind::Tolerance { form, value, datum } => {
                let sign = match form {
                    Form::Flatness => "⏥",
                    Form::Roundness => "○",
                    Form::Parallelism => "∥",
                    Form::Perpendicularity => "⊥",
                    Form::Position => "⌖",
                };
                format!("{sign} {} {datum}", number(*value))
                    .trim()
                    .to_owned()
            }
        };
        (mark.at, text)
    }));
    out.extend(spec.dims.iter().map(|dim| {
        let middle = std::array::from_fn(|i| (dim.a[i] + dim.b[i]) / 2.0);
        let length = (0..3)
            .map(|i| (dim.b[i] - dim.a[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        (middle, format!("{}{}", number(length), dim.tolerance))
    }));
    out
}

/// The sheet of the built `bodies` of `document` and the scale of its
/// views; the mass comes from the bodies' materials.
pub fn sheet(document: &Document, bodies: &Bodies, spec: &Spec) -> (Sheet, f64) {
    sheet_named(document, bodies, spec, &Names::default())
}

/// How the parts list calls a part and its material. The window passes the
/// names it shows itself.
pub struct Names<'a> {
    pub part: Box<dyn Fn(crate::model::StepId) -> String + 'a>,
    pub material: Box<dyn Fn(crate::model::StepId) -> String + 'a>,
}

impl Default for Names<'_> {
    fn default() -> Self {
        Names {
            part: Box::new(|id| format!("Деталь {}", id.0)),
            material: Box::new(|_| String::new()),
        }
    }
}

/// [`sheet`] with the parts called by `names`.
pub fn sheet_named(
    document: &Document,
    bodies: &Bodies,
    spec: &Spec,
    names: &Names<'_>,
) -> (Sheet, f64) {
    let mass: f64 = bodies
        .iter()
        .map(|(id, body)| {
            let volume = body.mass_properties(0.01).volume;
            document.material_of(*id).mass(volume)
        })
        .sum();
    let mut pulled = pulled_apart(bodies, spec.explode);
    if let Some(z) = spec.plan_at {
        pulled = pulled
            .iter()
            .filter_map(|(id, body)| Some((*id, shapeit_core::building::below(body, z)?)))
            .collect();
    }
    let rows: Vec<PartRow> = if spec.parts_list {
        crate::assembly::bill(document, bodies)
            .into_iter()
            .filter_map(|line| {
                let (min, max) = pulled.get(line.bodies.first()?)?.bounding_box();
                let id = line.bodies[0];
                Some(PartRow {
                    at: std::array::from_fn(|i| (min[i] + max[i]) / 2.0),
                    position: line.position,
                    name: if line.name == crate::commands::body_id(id) {
                        (names.part)(id)
                    } else {
                        line.name
                    },
                    count: line.count,
                    material: named_material(document, id, names),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let flat = spec
        .flat_pattern
        .then(|| flat_view(document, bodies))
        .flatten();
    compose_full(
        &solids(&pulled),
        spec,
        (mass > 0.0).then_some(mass),
        &rows,
        flat.as_ref(),
    )
}

/// Whether a point of the model lies on or in the box of `body`.
fn on_part(body: &shapeit_core::Body, at: [f64; 3]) -> bool {
    let (min, max) = body.bounding_box();
    (0..3).all(|i| (min[i] - 0.1..=max[i] + 0.1).contains(&at[i]))
}

/// The set of sheets `spec` asks for, each with the scale of its views: the
/// sheet of the whole model alone, or with the parts list and followed by a
/// sheet for every part of it.
pub fn pages(
    document: &Document,
    bodies: &Bodies,
    spec: &Spec,
    names: &Names<'_>,
) -> Vec<(Sheet, f64)> {
    if !spec.per_part {
        return vec![sheet_named(document, bodies, spec, names)];
    }
    let parts = crate::assembly::bill(document, bodies);
    let count = u32::try_from(parts.len() + 1).unwrap_or(u32::MAX);
    let mut first = spec.clone();
    first.parts_list = true;
    first.page = Some((1, count));
    let mut out = vec![sheet_named(document, bodies, &first, names)];
    for (number, line) in (2..).zip(parts) {
        let Some((&id, body)) = line.bodies.first().and_then(|id| bodies.get_key_value(id)) else {
            continue;
        };
        let mut own = spec.clone();
        own.page = Some((number, count));
        own.parts_list = false;
        own.explode = 0.0;
        own.scale = None;
        // Sizes and marks go on the sheet of the part they are on.
        own.dims
            .retain(|d| on_part(body, d.a) && on_part(body, d.b));
        own.marks.retain(|m| on_part(body, m.at));
        own.notes.retain(|n| on_part(body, n.at));
        own.details.retain(|d| on_part(body, d.at));
        own.title.name = if line.name == crate::commands::body_id(id) {
            (names.part)(id)
        } else {
            line.name.clone()
        };
        if !own.title.designation.is_empty() {
            own.title.designation = format!("{}.{:03}", spec.title.designation, line.position);
        }
        own.title.material = named_material(document, id, names);
        let alone: Bodies = std::iter::once((id, body.clone())).collect();
        out.push(sheet_named(document, &alone, &own, names));
    }
    out
}

/// The bodies as the exploded view shows them.
pub fn pulled_apart(bodies: &Bodies, factor: f64) -> Bodies {
    if factor <= 0.0 {
        return bodies.clone();
    }
    let offsets = crate::assembly::explode(bodies, factor);
    bodies
        .iter()
        .map(|(id, body)| {
            let by = offsets.get(id).copied().unwrap_or_default();
            (*id, body.translated(by))
        })
        .collect()
}

/// The assembly instruction (plan Д-16): one page for each part in the
/// order they were made, with everything added so far and the new part
/// numbered.
pub fn instruction(document: &Document, bodies: &Bodies, spec: &Spec) -> Vec<Sheet> {
    instruction_named(document, bodies, spec, &Names::default())
}

/// [`instruction`] with the parts called by `names`.
pub fn instruction_named(
    document: &Document,
    bodies: &Bodies,
    spec: &Spec,
    names: &Names<'_>,
) -> Vec<Sheet> {
    let mut page = spec.clone();
    page.views = vec![shapeit_drawing::View::Isometric];
    page.dimensions = false;
    page.hidden = false;
    page.section = false;
    page.notes.clear();
    page.requirements.clear();
    let mut shown = Bodies::new();
    bodies
        .iter()
        .enumerate()
        .map(|(step, (id, body))| {
            shown.insert(*id, body.clone());
            let (min, max) = body.bounding_box();
            let name = document
                .looks
                .get(id)
                .map(|l| l.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| (names.part)(*id));
            let row = PartRow {
                at: std::array::from_fn(|i| (min[i] + max[i]) / 2.0),
                position: step + 1,
                name,
                count: 1,
                material: named_material(document, *id, names),
            };
            compose_with(&solids(&shown), &page, None, &[row]).0
        })
        .collect()
}
