//! Drawings (plan phase 11): orthographic and isometric views with hidden
//! lines, a section with hatching, sheets of ГОСТ 2.301 with the title
//! block of ГОСТ 2.104, dimensions, and export to SVG, DXF and PDF.
//! Coordinates on a sheet are millimetres from its lower left corner.

pub mod annotate;
pub mod check;
pub mod export;
pub mod font;
pub mod project;
pub mod sheet;

pub use annotate::{Detail, Dim, Form, Mark, MarkKind};
pub use check::{Finding, check};
pub use export::{dxf, pdf, pdf_pages, svg};
pub use project::{Cut, Solid, View, project};
pub use sheet::{
    FlatView, Format, Note, PartRow, Spec, Standard, Title, compose, compose_full, compose_with,
};

pub type P2 = [f64; 2];
pub type V3 = [f64; 3];

/// What a line is, which sets its width and pattern (ГОСТ 2.303).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Visible,
    Hidden,
    /// Axes and centre marks.
    Centre,
    /// Dimensions, leaders and hatching.
    Thin,
    Frame,
    Text,
}

impl Layer {
    pub const ALL: [Layer; 6] = [
        Layer::Visible,
        Layer::Hidden,
        Layer::Centre,
        Layer::Thin,
        Layer::Frame,
        Layer::Text,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Visible => "VISIBLE",
            Layer::Hidden => "HIDDEN",
            Layer::Centre => "CENTRE",
            Layer::Thin => "THIN",
            Layer::Frame => "FRAME",
            Layer::Text => "TEXT",
        }
    }

    /// Line width, mm: a main line of 0.5 and thin ones of half of it.
    pub fn width(self) -> f64 {
        match self {
            Layer::Visible | Layer::Frame => 0.5,
            Layer::Hidden | Layer::Centre | Layer::Thin => 0.25,
            Layer::Text => 0.3,
        }
    }

    /// Lengths of dash and gap, mm; empty for a solid line.
    pub fn dashes(self) -> &'static [f64] {
        match self {
            Layer::Hidden => &[4.0, 1.5],
            Layer::Centre => &[10.0, 2.0, 1.0, 2.0],
            _ => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Line { a: P2, b: P2 },
    Circle { centre: P2, radius: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub layer: Layer,
    pub prim: Prim,
}

/// A finished sheet.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub width: f64,
    pub height: f64,
    pub items: Vec<Item>,
}

impl Sheet {
    pub fn line(&mut self, layer: Layer, a: P2, b: P2) {
        self.items.push(Item {
            layer,
            prim: Prim::Line { a, b },
        });
    }

    pub fn rect(&mut self, layer: Layer, lo: P2, hi: P2) {
        self.line(layer, lo, [hi[0], lo[1]]);
        self.line(layer, [hi[0], lo[1]], hi);
        self.line(layer, hi, [lo[0], hi[1]]);
        self.line(layer, [lo[0], hi[1]], lo);
    }

    /// Writes `text` of letters `height` mm tall from `at`, turned by
    /// `angle` radians.
    pub fn text(&mut self, at: P2, height: f64, angle: f64, text: &str) {
        let (sin, cos) = angle.sin_cos();
        for [a, b] in font::strokes(text, height) {
            let place = |p: P2| {
                [
                    at[0] + p[0] * cos - p[1] * sin,
                    at[1] + p[0] * sin + p[1] * cos,
                ]
            };
            self.line(Layer::Text, place(a), place(b));
        }
    }

    /// Text centred on `at` along its own direction.
    pub fn text_centred(&mut self, at: P2, height: f64, angle: f64, text: &str) {
        let half = font::width(text, height) / 2.0;
        let (sin, cos) = angle.sin_cos();
        self.text(
            [at[0] - half * cos, at[1] - half * sin],
            height,
            angle,
            text,
        );
    }
}
