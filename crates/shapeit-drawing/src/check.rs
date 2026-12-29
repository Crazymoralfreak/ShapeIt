//! Standards check of a drawing (plan Д-31): what ЕСКД asks that the
//! person can get wrong, with the standard and whether one button fixes it.

use crate::View;
use crate::sheet::{SCALES, Spec, Standard};

/// One thing to fix. `code` names the message; `standard` the clause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub standard: &'static str,
    pub fixable: bool,
}

fn finding(code: &'static str, standard: &'static str, fixable: bool) -> Finding {
    Finding {
        code,
        standard,
        fixable,
    }
}

/// `scale` is the one the sheet was drawn at.
pub fn check(spec: &Spec, scale: f64) -> Vec<Finding> {
    let mut out = Vec::new();
    if !SCALES.iter().any(|s| (s - scale).abs() < s * 1e-6) {
        out.push(finding("scale", "ГОСТ 2.302", true));
    }
    // The clauses below are those of ЕСКД.
    if spec.standard != Standard::Eskd {
        return out;
    }
    let t = &spec.title;
    for (value, code) in [
        (&t.name, "name"),
        (&t.designation, "designation"),
        (&t.material, "material"),
        (&t.author, "author"),
    ] {
        if value.trim().is_empty() {
            out.push(finding(code, "ГОСТ 2.104", false));
        }
    }
    if !spec.views.contains(&View::Front) {
        out.push(finding("front", "ГОСТ 2.305", true));
    }
    if !spec.dimensions {
        out.push(finding("dimensions", "ГОСТ 2.307", true));
    }
    if spec.requirements.iter().all(|r| r.trim().is_empty()) {
        out.push(finding("tolerances", "ГОСТ 30893.1", true));
    }
    out
}

/// The requirement the "tolerances" fix adds.
pub const GENERAL_TOLERANCES: &str = "Неуказанные предельные отклонения по ГОСТ 30893.1 - m";

/// Applies the fix of a fixable finding.
pub fn fix(spec: &mut Spec, code: &str) {
    match code {
        "scale" => spec.scale = None,
        "front" => spec.views.insert(0, View::Front),
        "dimensions" => spec.dimensions = true,
        "tolerances" => spec.requirements.push(GENERAL_TOLERANCES.to_owned()),
        _ => {}
    }
}
