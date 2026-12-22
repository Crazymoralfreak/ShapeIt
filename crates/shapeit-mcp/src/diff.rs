//! Two files compared body by body (Д-32): `shapeit diff a b`, the
//! "Compare with a file" window and the MCP tool. Bodies are paired by
//! name, then by where they are; a pair is the same, moved (same shape in
//! another place) or changed (faces added, changed and gone, as the
//! proposal shows them). Bodies of one file only are added or removed.

use std::path::Path;

use serde::Serialize;
use shapeit_core::Body;
use shapeit_core::compare;
use shapeit_io::Format;

use crate::files::Refusal;

/// What happened to a body.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    Same,
    Moved {
        by: [f64; 3],
    },
    Changed {
        volume_before: f64,
        volume_after: f64,
        faces_added: usize,
        faces_changed: usize,
        faces_removed: usize,
    },
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(flatten)]
    pub change: Change,
}

/// The shown bodies of a file, with their names: a `.shapeit` rebuilt, a
/// STEP read, or a mesh file brought in as it would be imported.
pub fn bodies_of(path: &Path) -> Result<Vec<(String, Body)>, Refusal> {
    let shown = |p: &Path| format!("{}", p.display());
    let format = Format::of_path(path)
        .ok_or_else(|| format!("{}: ShapeIt does not read files of this type", shown(path)))?;
    if format == Format::Shapeit {
        return crate::files::shown_bodies(path);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", shown(path)))?;
    let read = shapeit_document::import::read(
        format,
        &bytes,
        &|_| None,
        &shapeit_document::import::MeshOptions {
            recognise: false,
            ..shapeit_document::import::MeshOptions::default()
        },
    )
    .map_err(|e| format!("{}: {}", shown(path), e.detail))?;
    read.bodies
        .into_iter()
        .map(|incoming| match incoming.operation {
            shapeit_document::Operation::Import { data, .. } => data
                .build()
                .map(|b| (incoming.name, b))
                .map_err(|e| format!("{}: {}", shown(path), e.detail)),
            _ => Err(format!("{}: not a body", shown(path))),
        })
        .collect()
}

struct Summary {
    volume: f64,
    area: f64,
    min: [f64; 3],
    max: [f64; 3],
}

fn summary(body: &Body) -> Summary {
    let m = body.mass_properties(0.01);
    Summary {
        volume: m.volume,
        area: m.area,
        min: m.min,
        max: m.max,
    }
}

/// How much of the two boxes overlaps, 0–1.
fn overlap(a: &Summary, b: &Summary) -> f64 {
    let vol =
        |lo: [f64; 3], hi: [f64; 3]| (0..3).map(|i| (hi[i] - lo[i]).max(0.0)).product::<f64>();
    let lo: [f64; 3] = std::array::from_fn(|i| a.min[i].max(b.min[i]));
    let hi: [f64; 3] = std::array::from_fn(|i| a.max[i].min(b.max[i]));
    let both = vol(lo, hi);
    let union = vol(a.min, a.max) + vol(b.min, b.max) - both;
    if union > 0.0 { both / union } else { 0.0 }
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn compare_pair(a: &Body, sa: &Summary, b: &Body, sb: &Summary) -> Change {
    let size = (0..3).map(|i| sa.max[i] - sa.min[i]).fold(0.0, f64::max);
    let tol = compare::tolerance(size);
    let same_size =
        (0..3).all(|i| ((sa.max[i] - sa.min[i]) - (sb.max[i] - sb.min[i])).abs() <= tol);
    let same_volume = (sa.volume - sb.volume).abs() <= sa.volume.abs().max(1.0) * 1e-4;
    let same_area = (sa.area - sb.area).abs() <= sa.area.abs().max(1.0) * 1e-3;
    let by: [f64; 3] = std::array::from_fn(|i| sb.min[i] - sa.min[i]);
    let moved = by.iter().any(|d| d.abs() > tol);
    // The same volume, area and box: the same body, however its faces are
    // split (a STEP or a mesh of it splits them differently).
    if same_size && same_volume && same_area && !moved {
        return Change::Same;
    }
    if same_size && same_volume && same_area {
        return Change::Moved { by: by.map(round) };
    }
    if same_size && same_volume && moved {
        let back = b.translated(by.map(|d| -d));
        let faces = compare::faces(&a.mesh(0.01), &back.mesh(0.01), tol);
        if faces.is_empty() {
            return Change::Moved { by: by.map(round) };
        }
    }
    let faces = compare::faces(&a.mesh(0.01), &b.mesh(0.01), tol);
    if faces.is_empty() && same_volume {
        return Change::Same;
    }
    Change::Changed {
        volume_before: round(sa.volume),
        volume_after: round(sb.volume),
        faces_added: faces.added.len(),
        faces_changed: faces.changed.len(),
        faces_removed: faces.removed.len(),
    }
}

/// The bodies of `before` and `after` paired and compared.
pub fn diff_bodies(before: &[(String, Body)], after: &[(String, Body)]) -> Vec<Row> {
    let sa: Vec<Summary> = before.iter().map(|b| summary(&b.1)).collect();
    let sb: Vec<Summary> = after.iter().map(|b| summary(&b.1)).collect();
    let mut taken = vec![false; after.len()];
    let mut pairs: Vec<(usize, Option<usize>)> = Vec::new();
    // By name first, when the name is one of a kind on both sides.
    let unique =
        |list: &[(String, Body)], name: &str| list.iter().filter(|b| b.0 == name).count() == 1;
    for (i, (name, _)) in before.iter().enumerate() {
        let found = after
            .iter()
            .position(|b| b.0 == *name)
            .filter(|&j| !taken[j] && unique(before, name) && unique(after, name));
        if let Some(j) = found {
            taken[j] = true;
        }
        pairs.push((i, found));
    }
    // Then by the box that overlaps most, or the same size elsewhere.
    for pair in pairs.iter_mut().filter(|p| p.1.is_none()) {
        let i = pair.0;
        let best = (0..after.len())
            .filter(|&j| !taken[j])
            .map(|j| (j, overlap(&sa[i], &sb[j])))
            .filter(|(_, o)| *o > 0.3)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(j, _)| j);
        if let Some(j) = best {
            taken[j] = true;
            pair.1 = Some(j);
        }
    }
    let mut rows: Vec<Row> = pairs
        .into_iter()
        .map(|(i, j)| match j {
            Some(j) => Row {
                before: Some(before[i].0.clone()),
                after: Some(after[j].0.clone()),
                change: compare_pair(&before[i].1, &sa[i], &after[j].1, &sb[j]),
            },
            None => Row {
                before: Some(before[i].0.clone()),
                after: None,
                change: Change::Removed,
            },
        })
        .collect();
    for (j, (name, _)) in after.iter().enumerate() {
        if !taken[j] {
            rows.push(Row {
                before: None,
                after: Some(name.clone()),
                change: Change::Added,
            });
        }
    }
    rows
}

pub fn diff(before: &Path, after: &Path) -> Result<Vec<Row>, Refusal> {
    let a = bodies_of(before)?;
    let b = bodies_of(after)?;
    Ok(diff_bodies(&a, &b))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use shapeit_core::{Boolean, Primitive};

    fn block(at: [f64; 3]) -> Body {
        Primitive::Box {
            size: [20.0, 10.0, 5.0],
        }
        .build(at)
        .unwrap()
    }

    #[test]
    fn same_moved_changed_added_and_removed() {
        let hole = Primitive::Cylinder {
            radius: 2.0,
            height: 10.0,
        }
        .build([10.0, 5.0, -1.0])
        .unwrap();
        let before = vec![
            ("A".to_owned(), block([0.0; 3])),
            ("B".to_owned(), block([50.0, 0.0, 0.0])),
            ("C".to_owned(), block([0.0, 50.0, 0.0])),
            ("D".to_owned(), block([100.0, 0.0, 0.0])),
        ];
        let after = vec![
            ("A".to_owned(), block([0.0; 3])),
            ("B".to_owned(), block([60.0, 0.0, 0.0])),
            (
                "C".to_owned(),
                block([0.0, 50.0, 0.0])
                    .boolean(Boolean::Difference, &hole.translated([0.0, 50.0, 0.0]))
                    .unwrap(),
            ),
            ("E".to_owned(), block([0.0, 0.0, 50.0])),
        ];
        let rows = diff_bodies(&before, &after);
        let change = |n: &str| {
            rows.iter()
                .find(|r| r.before.as_deref() == Some(n) || r.after.as_deref() == Some(n))
                .map(|r| r.change.clone())
        };
        assert_eq!(change("A"), Some(Change::Same));
        assert_eq!(
            change("B"),
            Some(Change::Moved {
                by: [10.0, 0.0, 0.0]
            })
        );
        assert!(
            matches!(change("C"), Some(Change::Changed { faces_added, .. }) if faces_added >= 1)
        );
        assert_eq!(change("D"), Some(Change::Removed));
        assert_eq!(change("E"), Some(Change::Added));
    }
}
