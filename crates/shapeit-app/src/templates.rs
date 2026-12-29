//! Templates of new documents (plan Д-1): an empty model that already has
//! the units and the named sizes a kind of work needs.

use shapeit_document::variables::Variable;
use shapeit_document::{Document, Units};

/// How many there are; [`name_key`] and the rest take 0 up to this.
pub const COUNT: usize = 3;

pub fn name_key(index: usize) -> &'static str {
    match index {
        0 => "template-print",
        1 => "template-sheet",
        _ => "template-inch",
    }
}

pub fn about_key(index: usize) -> &'static str {
    match index {
        0 => "template-print-about",
        1 => "template-sheet-about",
        _ => "template-inch-about",
    }
}

pub fn document(index: usize) -> Document {
    let mut document = Document::default();
    let sizes: &[(&str, &str)] = match index {
        // A wall two lines of a 0.4 nozzle thick, a sliding fit, a layer.
        0 => &[("wall", "1.6"), ("gap", "0.2"), ("layer", "0.2")],
        1 => &[("thickness", "1"), ("radius", "1"), ("relief", "thickness")],
        _ => {
            document.units = Units::In;
            &[]
        }
    };
    document.variables = sizes
        .iter()
        .map(|&(name, expression)| Variable {
            name: name.to_owned(),
            expression: expression.to_owned(),
            comment: String::new(),
        })
        .collect();
    document
}
