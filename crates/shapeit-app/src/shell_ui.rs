//! The faces a shell leaves open, clicked while its card is up.
//!
//! The clicks are taken on the body as it was before the shell: a face
//! already open is gone from the one shown, and a click into its opening
//! closes it again.

use std::sync::Arc;

use eframe::egui;
use shapeit_core::Mesh;
use shapeit_render::glam::{DVec2, DVec3};

use crate::ShapeItApp;
use crate::feature_card::{CardAction, Kind};

/// The body before the shell and the outlines of its open faces.
pub struct Openings {
    mesh: Arc<Mesh>,
    /// For each open face: a point on it, as the card has it, and the
    /// lines round it.
    drawn: Vec<([f64; 3], Vec<[DVec3; 2]>)>,
}

impl Openings {
    pub fn new(mesh: Arc<Mesh>) -> Self {
        Self {
            mesh,
            drawn: Vec::new(),
        }
    }

    /// The face the ray meets first of what the section leaves, as the
    /// distance and the point that names the face.
    fn under(
        &self,
        origin: DVec3,
        way: DVec3,
        cut_away: impl Fn(DVec3) -> bool,
    ) -> Option<(f64, [f64; 3])> {
        let mesh = &self.mesh;
        let corner = |t: usize, k: usize| {
            DVec3::from(mesh.positions[mesh.indices[t * 3 + k] as usize].map(f64::from))
        };
        let (away, face) = mesh
            .along_ray(origin.to_array(), way.to_array())
            .into_iter()
            .filter_map(|t| {
                let k = t as usize;
                let away = crate::document::hit(origin, way, [0, 1, 2].map(|i| corner(k, i)))?;
                (!cut_away(origin + way * away)).then_some((away, mesh.face_of(t)?))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let point = crate::picking::face_point(mesh, mesh.face_root(face))?;
        Some((away, point))
    }

    /// Keeps the outlines in step with the open `faces`.
    fn follow(&mut self, faces: &[[f64; 3]]) {
        self.drawn.retain(|(point, _)| faces.contains(point));
        for point in faces {
            if !self.drawn.iter().any(|(p, _)| p == point) {
                let lines = outline(&self.mesh, *point);
                self.drawn.push((*point, lines));
            }
        }
    }
}

/// The lines round the face that `point` names: the sides only one of its
/// triangles has.
fn outline(mesh: &Mesh, point: [f64; 3]) -> Vec<[DVec3; 2]> {
    let Some(face) = mesh
        .face_roots()
        .find(|&k| crate::picking::face_point(mesh, k) == Some(point))
    else {
        return Vec::new();
    };
    let mut sides = std::collections::HashMap::new();
    for member in mesh.face_members(face) {
        let Some(&(start, end)) = mesh.faces.get(member) else {
            continue;
        };
        for t in start as usize..end as usize {
            let at = [0, 1, 2].map(|k| mesh.positions[mesh.indices[t * 3 + k] as usize]);
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                // Zero and minus zero are one place.
                let key = |i: usize| at[i].map(|v| (v + 0.0).to_bits());
                let side = (key(a).min(key(b)), key(a).max(key(b)));
                sides
                    .entry(side)
                    .or_insert((0, [at[a], at[b]].map(|p| DVec3::from(p.map(f64::from)))))
                    .0 += 1;
            }
        }
    }
    sides
        .into_values()
        .filter_map(|(count, line)| (count == 1).then_some(line))
        .collect()
}

impl ShapeItApp {
    pub(crate) fn shelling(&self) -> bool {
        self.feature
            .as_ref()
            .is_some_and(|c| c.openings.is_some() && matches!(c.kind, Kind::Shell { .. }))
    }

    /// A click in the view while the shell card is up: the face under it is
    /// opened, or closed again.
    pub(crate) fn toggle_opening(&mut self, at: egui::Pos2) {
        let Some((rect, _)) = self.viewport.last else {
            return;
        };
        let d = at - rect.center();
        let (origin, way) = self.viewport.camera.ray(
            DVec2::new(f64::from(d.x), f64::from(d.y)),
            f64::from(rect.width()),
            f64::from(rect.height()),
        );
        self.toggle_opening_along(origin, way);
    }

    pub(crate) fn toggle_opening_along(&mut self, origin: DVec3, way: DVec3) {
        let in_front = self.workspace.hit(origin, way);
        let Some(card) = &mut self.feature else {
            return;
        };
        let (Kind::Shell { body, faces }, Some(openings)) = (&mut card.kind, &card.openings) else {
            return;
        };
        let workspace = &self.workspace;
        let Some((away, point)) = openings.under(origin, way, |p| workspace.cut_away(p)) else {
            return;
        };
        // Another part in front of the body takes the click for itself.
        if in_front.is_some_and(|(d, other, _)| other != *body && d < away - 1e-6) {
            return;
        }
        match faces.iter().position(|p| *p == point) {
            Some(k) => {
                faces.remove(k);
            }
            None => faces.push(point),
        }
        self.feature_action(CardAction::Changed);
    }

    /// The outlines of the faces the shell leaves open.
    pub(crate) fn draw_openings(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        palette: &shapeit_ui_kit::Palette,
    ) {
        let Some(card) = &mut self.feature else {
            return;
        };
        let (Kind::Shell { faces, .. }, Some(openings)) = (&card.kind, &mut card.openings) else {
            return;
        };
        openings.follow(faces);
        let project = self
            .viewport
            .camera
            .projector(f64::from(rect.width()), f64::from(rect.height()));
        let screen =
            |p: DVec3| project(p).map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32));
        let painter = ui.painter_at(rect);
        let stroke = egui::Stroke::new(2.5, palette.accent);
        for [a, b] in openings.drawn.iter().flat_map(|(_, lines)| lines) {
            if let (Some(a), Some(b)) = (screen(*a), screen(*b)) {
                painter.line_segment([a, b], stroke);
            }
        }
    }
}
