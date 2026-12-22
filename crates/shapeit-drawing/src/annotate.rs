//! What a person adds to the views: dimensions with tolerances, marks on
//! leaders and detail views (plan phase 11, Д-28).

use serde::{Deserialize, Serialize};

use crate::{Layer, P2, Prim, Sheet, View, font};

const TEXT: f64 = 3.5;

/// The geometric tolerances of ГОСТ 2.308 that are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Flatness,
    Roundness,
    Parallelism,
    Perpendicularity,
    Position,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MarkKind {
    Text {
        text: String,
    },
    /// "M6", "M8x1-6g": led out as written.
    Thread {
        size: String,
    },
    /// A fillet weld of leg `leg`, all round or not (ГОСТ 2.312).
    Weld {
        leg: f64,
        #[serde(default)]
        around: bool,
    },
    /// Surface roughness Ra, µm (ГОСТ 2.309).
    Roughness {
        ra: f64,
    },
    /// A datum letter.
    Datum {
        letter: String,
    },
    Tolerance {
        form: Form,
        value: f64,
        #[serde(default)]
        datum: String,
    },
}

/// A mark led from a point of the model, drawn on one view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    #[serde(default = "front")]
    pub view: View,
    pub at: [f64; 3],
    #[serde(flatten)]
    pub what: MarkKind,
}

/// A dimension between two points of the model, on one view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dim {
    #[serde(default = "front")]
    pub view: View,
    pub a: [f64; 3],
    pub b: [f64; 3],
    /// How far from the points its line stands on the paper, mm.
    #[serde(default = "offset")]
    pub offset: f64,
    /// Written after the value: "±0,1", "H7".
    #[serde(default)]
    pub tolerance: String,
}

/// A part of a view drawn again, larger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Detail {
    #[serde(default = "front")]
    pub view: View,
    pub at: [f64; 3],
    /// The radius taken, mm of the model.
    pub radius: f64,
    /// Paper to model.
    pub scale: f64,
}

fn front() -> View {
    View::Front
}

fn offset() -> f64 {
    10.0
}

fn arrow(sheet: &mut Sheet, tip: P2, along: P2) {
    for side in [-1.0, 1.0] {
        let end = [
            tip[0] - along[0] * 3.0 - along[1] * side * 0.6,
            tip[1] - along[1] * 3.0 + along[0] * side * 0.6,
        ];
        sheet.line(Layer::Thin, tip, end);
    }
}

/// An aligned dimension from `a` to `b` on paper.
pub(crate) fn dimension(sheet: &mut Sheet, a: P2, b: P2, offset: f64, text: &str) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    if length < 1e-6 {
        return;
    }
    let mut along = [d[0] / length, d[1] / length];
    let (mut a, mut b) = (a, b);
    // Numbers read from below and from the right.
    if along[0] < -1e-9 || (along[0].abs() <= 1e-9 && along[1] < 0.0) {
        std::mem::swap(&mut a, &mut b);
        along = [-along[0], -along[1]];
    }
    // The line stands below, or to the left of, the points.
    let mut out = [along[1], -along[0]];
    if along[0].abs() <= 1e-9 {
        out = [-1.0, 0.0];
    }
    let moved = |p: P2, by: f64| [p[0] + out[0] * by, p[1] + out[1] * by];
    let (c, e) = (moved(a, offset), moved(b, offset));
    sheet.line(Layer::Thin, a, moved(a, offset + 2.0));
    sheet.line(Layer::Thin, b, moved(b, offset + 2.0));
    sheet.line(Layer::Thin, c, e);
    arrow(sheet, e, along);
    arrow(sheet, c, [-along[0], -along[1]]);
    let middle = [(c[0] + e[0]) / 2.0, (c[1] + e[1]) / 2.0];
    let at = [middle[0] - along[1], middle[1] + along[0]];
    sheet.text_centred(at, TEXT, along[1].atan2(along[0]), text);
}

/// The sign of a geometric tolerance in a square at `at`, 7 mm.
fn sign(sheet: &mut Sheet, at: P2, form: Form) {
    let p = |x: f64, y: f64| [at[0] + x, at[1] + y];
    match form {
        Form::Flatness => {
            for (a, b) in [
                (p(1.5, 2.5), p(4.5, 2.5)),
                (p(4.5, 2.5), p(5.5, 4.5)),
                (p(5.5, 4.5), p(2.5, 4.5)),
                (p(2.5, 4.5), p(1.5, 2.5)),
            ] {
                sheet.line(Layer::Thin, a, b);
            }
        }
        Form::Roundness => circle(sheet, p(3.5, 3.5), 2.0),
        Form::Parallelism => {
            sheet.line(Layer::Thin, p(1.5, 1.5), p(3.5, 5.5));
            sheet.line(Layer::Thin, p(3.5, 1.5), p(5.5, 5.5));
        }
        Form::Perpendicularity => {
            sheet.line(Layer::Thin, p(1.5, 1.5), p(5.5, 1.5));
            sheet.line(Layer::Thin, p(3.5, 1.5), p(3.5, 5.5));
        }
        Form::Position => {
            circle(sheet, p(3.5, 3.5), 1.6);
            sheet.line(Layer::Thin, p(0.8, 3.5), p(6.2, 3.5));
            sheet.line(Layer::Thin, p(3.5, 0.8), p(3.5, 6.2));
        }
    }
}

fn circle(sheet: &mut Sheet, centre: P2, radius: f64) {
    sheet.items.push(crate::Item {
        layer: Layer::Thin,
        prim: Prim::Circle { centre, radius },
    });
}

/// A leader from `on` and the mark at its shelf.
pub(crate) fn mark(
    sheet: &mut Sheet,
    on: P2,
    lift: f64,
    what: &MarkKind,
    number: &dyn Fn(f64) -> String,
) {
    let bend = [on[0] + 8.0, on[1] + lift];
    sheet.line(Layer::Thin, on, bend);
    let k = (bend[0] - on[0]).hypot(bend[1] - on[1]).max(1e-6);
    arrow(sheet, on, [(on[0] - bend[0]) / k, (on[1] - bend[1]) / k]);
    let shelf = |sheet: &mut Sheet, width: f64| {
        sheet.line(Layer::Thin, bend, [bend[0] + width, bend[1]]);
    };
    let written = |sheet: &mut Sheet, text: &str| {
        shelf(sheet, font::width(text, TEXT) + 1.0);
        sheet.text([bend[0] + 0.5, bend[1] + 1.0], TEXT, 0.0, text);
    };
    match what {
        MarkKind::Text { text } => written(sheet, text),
        MarkKind::Thread { size } => written(sheet, size),
        MarkKind::Weld { leg, around } => {
            let text = format!("К{}", number(*leg));
            written(sheet, &format!("    {text}"));
            // The triangle of a fillet weld under the size.
            let x = bend[0] + 0.8;
            let y = bend[1] + 1.0;
            sheet.line(Layer::Thin, [x, y], [x + 3.0, y]);
            sheet.line(Layer::Thin, [x, y], [x, y + 3.0]);
            sheet.line(Layer::Thin, [x + 3.0, y], [x, y + 3.0]);
            if *around {
                circle(sheet, bend, 1.5);
            }
        }
        MarkKind::Roughness { ra } => {
            let text = format!("Ra {}", number(*ra));
            let width = font::width(&text, TEXT) + 8.0;
            shelf(sheet, width);
            // The sign stands on the shelf.
            let [x, y] = [bend[0] + 1.0, bend[1]];
            sheet.line(Layer::Thin, [x, y + 3.0], [x + 1.75, y]);
            sheet.line(Layer::Thin, [x + 1.75, y], [x + 5.0, y + 6.0]);
            sheet.line(Layer::Thin, [x + 5.0, y + 6.0], [x + width - 1.0, y + 6.0]);
            sheet.text([x + 6.0, y + 1.0], TEXT, 0.0, &text);
        }
        MarkKind::Datum { letter } => {
            sheet.rect(Layer::Thin, bend, [bend[0] + 7.0, bend[1] + 7.0]);
            sheet.text_centred([bend[0] + 3.5, bend[1] + 1.75], TEXT, 0.0, letter);
        }
        MarkKind::Tolerance { form, value, datum } => {
            let text = number(*value);
            let value_width = font::width(&text, TEXT) + 3.0;
            let mut x = bend[0] + 7.0;
            sheet.rect(Layer::Thin, bend, [x, bend[1] + 7.0]);
            sign(sheet, bend, *form);
            sheet.rect(Layer::Thin, [x, bend[1]], [x + value_width, bend[1] + 7.0]);
            sheet.text([x + 1.5, bend[1] + 1.75], TEXT, 0.0, &text);
            x += value_width;
            if !datum.is_empty() {
                sheet.rect(Layer::Thin, [x, bend[1]], [x + 7.0, bend[1] + 7.0]);
                sheet.text_centred([x + 3.5, bend[1] + 1.75], TEXT, 0.0, datum);
            }
        }
    }
}

/// The part of the segment inside the circle, if any.
pub(crate) fn clip(a: P2, b: P2, centre: P2, radius: f64) -> Option<[P2; 2]> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let f = [a[0] - centre[0], a[1] - centre[1]];
    let (qa, qb) = (d[0] * d[0] + d[1] * d[1], 2.0 * (f[0] * d[0] + f[1] * d[1]));
    let qc = f[0] * f[0] + f[1] * f[1] - radius * radius;
    let root = qb * qb - 4.0 * qa * qc;
    if qa < 1e-12 || root <= 0.0 {
        return None;
    }
    let from = ((-qb - root.sqrt()) / (2.0 * qa)).max(0.0);
    let to = ((-qb + root.sqrt()) / (2.0 * qa)).min(1.0);
    let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
    (to > from).then(|| [at(from), at(to)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_to_the_circle_of_a_detail() {
        let cut = clip([-10.0, 0.0], [10.0, 0.0], [0.0, 0.0], 3.0);
        assert_eq!(cut, Some([[-3.0, 0.0], [3.0, 0.0]]));
        assert_eq!(clip([-10.0, 5.0], [10.0, 5.0], [0.0, 0.0], 3.0), None);
        assert_eq!(
            clip([0.0, 0.0], [1.0, 0.0], [0.0, 0.0], 3.0),
            Some([[0.0, 0.0], [1.0, 0.0]])
        );
    }
}
