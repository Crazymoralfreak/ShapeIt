//! Sizes as text: in the document's units, with the decimals chosen in
//! the settings, a decimal comma in the Russian interface, and a "≈" in
//! front of a number that comes from a mesh.

use shapeit_core::measure::{Between, EdgeShape, FaceShape, Measure, Measured};
use shapeit_document::Units;
use shapeit_i18n::{Language, Localizer};

/// Writes sizes for the view and the status line.
pub struct Sizes<'a> {
    pub units: Units,
    pub decimals: usize,
    pub tr: &'a Localizer,
}

/// `value` with exactly `decimals` digits after the separator.
pub fn fixed(value: f64, decimals: usize, comma: bool) -> String {
    let mut text = format!("{value:.decimals$}");
    if text.starts_with('-') && text[1..].chars().all(|c| c == '0' || c == '.') {
        text.remove(0);
    }
    if comma {
        text = text.replace('.', ",");
    }
    text
}

/// The short name of `units` in the interface language: "мм", "in".
pub fn unit_name(tr: &Localizer, units: Units) -> String {
    match units {
        Units::Mm => tr.tr("unit-mm"),
        Units::Cm => tr.tr("unit-cm"),
        Units::M => tr.tr("unit-m"),
        Units::In => tr.tr("unit-in"),
    }
}

/// A length typed in `units`, for a document command: a number in
/// millimetres when it is one, otherwise the text as typed (an expression
/// with variables, which the document works out in millimetres).
pub fn typed_length(text: &str, units: Units) -> serde_json::Value {
    match shapeit_numbers::evaluate_plain(text) {
        Ok(value) => serde_json::json!(value * units.millimetres()),
        Err(_) => serde_json::json!(text.trim()),
    }
}

/// A length in millimetres as text in `units`, for a field.
pub fn length_text(mm: f64, units: Units) -> String {
    shapeit_numbers::format(mm / units.millimetres(), 6, false)
}

impl Sizes<'_> {
    fn comma(&self) -> bool {
        self.tr.language() == Language::Russian
    }

    fn unit(&self) -> String {
        unit_name(self.tr, self.units)
    }

    fn number(&self, value: f64) -> String {
        fixed(value, self.decimals, self.comma())
    }

    /// A length given in millimetres.
    pub fn length(&self, mm: f64) -> String {
        format!(
            "{} {}",
            self.number(mm / self.units.millimetres()),
            self.unit()
        )
    }

    pub fn area(&self, mm2: f64) -> String {
        let f = self.units.millimetres();
        format!("{} {}²", self.number(mm2 / (f * f)), self.unit())
    }

    pub fn volume(&self, mm3: f64) -> String {
        let f = self.units.millimetres();
        format!("{} {}³", self.number(mm3 / (f * f * f)), self.unit())
    }

    /// A mass given in grams: grams below a kilogram, kilograms above.
    pub fn mass(&self, grams: f64) -> String {
        if grams.abs() >= 1000.0 {
            format!("{} {}", self.number(grams / 1000.0), self.tr.tr("unit-kg"))
        } else {
            format!("{} {}", self.number(grams), self.tr.tr("unit-g"))
        }
    }

    pub fn angle(&self, degrees: f64) -> String {
        format!("{}°", fixed(degrees, self.decimals.min(2), self.comma()))
    }

    /// Two or three sizes of a box: "40,00 × 30,00 мм".
    pub fn sides(&self, sides: &[f64]) -> String {
        let f = self.units.millimetres();
        let numbers: Vec<String> = sides.iter().map(|s| self.number(s / f)).collect();
        format!("{} {}", numbers.join(" × "), self.unit())
    }

    /// A point: "X 1,00; Y 2,00; Z 0,00 мм".
    pub fn point(&self, p: [f64; 3]) -> String {
        let f = self.units.millimetres();
        format!(
            "X {}; Y {}; Z {} {}",
            self.number(p[0] / f),
            self.number(p[1] / f),
            self.number(p[2] / f),
            self.unit()
        )
    }

    fn approx(exact: bool, text: String) -> String {
        if exact { text } else { format!("≈ {text}") }
    }

    /// The lines of the label of a measured part, most telling first.
    pub fn of(&self, measured: &Measured) -> Vec<String> {
        let lines = match &measured.measure {
            Measure::Edge { length, shape, .. } => match shape {
                EdgeShape::Circle {
                    radius, degrees, ..
                } if *degrees >= 360.0 => vec![
                    format!("Ø {}", self.length(2.0 * radius)),
                    format!("R {}", self.length(*radius)),
                ],
                EdgeShape::Circle {
                    radius, degrees, ..
                } => vec![
                    format!("R {}", self.length(*radius)),
                    format!("{} · {}", self.angle(*degrees), self.length(*length)),
                ],
                _ => vec![self.length(*length)],
            },
            Measure::Face {
                area,
                perimeter,
                shape,
                ..
            } => {
                let mut lines = match shape {
                    FaceShape::Cylinder { radius, height, .. } => vec![
                        format!("Ø {}", self.length(2.0 * radius)),
                        format!("H {}", self.length(*height)),
                    ],
                    FaceShape::Sphere { radius, .. } => {
                        vec![format!("Ø {}", self.length(2.0 * radius))]
                    }
                    FaceShape::Plane {
                        sides: Some(sides), ..
                    } => vec![self.sides(sides)],
                    _ => vec![],
                };
                lines.push(format!("S {}", self.area(*area)));
                if *perimeter > 0.0 {
                    lines.push(format!("P {}", self.length(*perimeter)));
                }
                lines
            }
            Measure::Vertex { at } => vec![self.point(*at)],
        };
        lines
            .into_iter()
            .map(|l| Self::approx(measured.exact, l))
            .collect()
    }

    /// The label of the gap between two parts.
    pub fn between(&self, b: &Between) -> String {
        let mut text = self.length(b.distance);
        if let Some(angle) = b.angle {
            text = format!("{text} · {}", self.angle(angle));
        }
        Self::approx(b.exact, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_are_fixed_and_the_comma_follows_the_language() {
        assert_eq!(fixed(40.0, 2, true), "40,00");
        assert_eq!(fixed(1.23456, 3, false), "1.235");
        assert_eq!(fixed(-0.0001, 2, false), "0.00");
        let tr = Localizer::new(Language::Russian);
        let sizes = Sizes {
            units: Units::Cm,
            decimals: 2,
            tr: &tr,
        };
        assert_eq!(sizes.length(40.0), "4,00 см");
        assert_eq!(sizes.area(1200.0), "12,00 см²");
        assert_eq!(sizes.angle(90.0), "90,00°");
    }
}
