//! Features of plastic parts (Д-22): a boss for a heat-set insert or a
//! self-tapping screw, a rib, a cantilever snap fit, a vent grille, and the
//! lip and groove where two halves of a case meet. Each stands on the xy
//! plane, ready to be joined to a wall (or, the groove, cut from it).

use shapeit_core::{Body, Result};

use crate::fasteners::stadium;
use crate::shapes::{hole, outer, prism, slab, turned};
use crate::standards::{MATERIAL_NAMES, metric};
use crate::{Category, Generator, Outcome, Values, angle, calc, choice, impossible, length, load};

const SMALL_SIZES: &[&str] = &["M2", "M2.5", "M3", "M4", "M5", "M6"];

fn build_boss(v: &Values) -> Result<Body> {
    let size = v.text("size")?;
    let m = metric(size).ok_or_else(|| impossible(format!("there is no thread {size}")))?;
    let height = v.number("height")?;
    let (bore, depth) = if v.text("fastener")? == "insert" {
        (m.insert[0], (m.insert[1] + 1.0).min(height))
    } else {
        (0.85 * m.d, height)
    };
    let r0 = v.number("outer")? / 2.0;
    let top = r0 - height * v.number("draft")?.to_radians().tan();
    let rh = bore / 2.0;
    if top - rh < 0.5 {
        return Err(impossible(format!(
            "the wall around the {bore:.1} mm hole is thinner than 0.5 mm; make the boss wider"
        )));
    }
    let mut points = if depth >= height {
        vec![[rh, 0.0]]
    } else {
        vec![[0.0, 0.0]]
    };
    points.extend([[r0, 0.0], [top, height], [rh, height]]);
    if depth < height {
        points.extend([[rh, height - depth], [0.0, height - depth]]);
    }
    turned(points)
}

fn build_rib(v: &Values) -> Result<Body> {
    let (l, h, t) = (
        v.number("length")?,
        v.number("height")?,
        v.number("thickness")?,
    );
    let taper = h * v.number("draft")?.to_radians().tan();
    if t / 2.0 - taper < 0.1 {
        return Err(impossible(
            "the draft leaves no top on the rib; make it thicker or lower",
        ));
    }
    slab(
        vec![
            [-t / 2.0, 0.0],
            [t / 2.0, 0.0],
            [t / 2.0 - taper, h],
            [-t / 2.0 + taper, h],
        ],
        l,
    )
}

fn rib_calc(v: &Values) -> Result<Vec<Outcome>> {
    let ratio = v.number("thickness")? / v.number("wall")?;
    Ok(vec![
        calc::value("rib_ratio", "calc-rib-ratio", ratio, "", "t / s ≤ 0,6"),
        calc::safety("safety", "calc-sink-safety", 0.6 / ratio, "t / s ≤ 0,6"),
    ])
}

fn build_snap(v: &Values) -> Result<Body> {
    let (l, t, w, h) = (
        v.number("length")?,
        v.number("thickness")?,
        v.number("width")?,
        v.number("hook")?,
    );
    let rise = h / v.number("lead_in")?.to_radians().tan();
    if rise >= l * 0.6 {
        return Err(impossible(
            "the hook takes most of the beam; make it longer or the lead-in steeper",
        ));
    }
    slab(
        vec![
            [0.0, 0.0],
            [t, 0.0],
            [t, l - rise],
            [t + h, l - rise],
            [t, l],
            [0.0, l],
        ],
        w,
    )
}

fn snap_calc(v: &Values) -> Result<Vec<Outcome>> {
    let name = v.text("material")?;
    let material = crate::standards::material_named(name)
        .ok_or_else(|| impossible(format!("there is no material {name}")))?;
    if material.strain <= 0.0 {
        return Err(impossible(format!(
            "{name} is not a plastic for a snap fit"
        )));
    }
    Ok(calc::snap(
        v.number("length")?,
        v.number("thickness")?,
        v.number("width")?,
        v.number("hook")?,
        v.number("lead_in")?,
        material,
    ))
}

fn build_vent(v: &Values) -> Result<Body> {
    let (w, h, th) = (
        v.number("width")?,
        v.number("height")?,
        v.number("thickness")?,
    );
    let (slot, pitch, margin) = (v.number("slot")?, v.number("pitch")?, v.number("margin")?);
    if pitch < slot + 0.4 {
        return Err(impossible(format!(
            "slots {slot} mm wide need a pitch of at least {} mm",
            slot + 0.4
        )));
    }
    let along = w - 2.0 * margin;
    let across = h - 2.0 * margin - slot;
    if along <= slot || across < 0.0 {
        return Err(impossible("the margins leave no room for slots"));
    }
    let n = (across / pitch).floor() as usize + 1;
    let first = -((n - 1) as f64) * pitch / 2.0;
    let holes = (0..n)
        .map(|i| stadium([0.0, first + i as f64 * pitch], along, slot, true))
        .collect();
    let (hw, hh) = (w / 2.0, h / 2.0);
    prism(
        outer(vec![[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]]),
        holes,
        0.0,
        th,
    )
}

fn rectangle(l: f64, w: f64) -> Vec<[f64; 2]> {
    let (a, b) = (l / 2.0, w / 2.0);
    vec![[-a, -b], [a, -b], [a, b], [-a, b]]
}

fn build_lip(v: &Values) -> Result<Body> {
    let (l, w, wall, h) = (
        v.number("length")?,
        v.number("width")?,
        v.number("wall")?,
        v.number("height")?,
    );
    let c = v.number("clearance")?;
    if l <= 2.0 * wall + 1.0 || w <= 2.0 * wall + 1.0 {
        return Err(impossible("the case is smaller than its walls"));
    }
    let (grow, extra) = if v.text("kind")? == "groove" {
        (c, c)
    } else {
        (0.0, 0.0)
    };
    prism(
        outer(rectangle(l - wall + 2.0 * grow, w - wall + 2.0 * grow)),
        vec![hole(rectangle(
            l - 2.0 * wall - 2.0 * grow,
            w - 2.0 * wall - 2.0 * grow,
        ))],
        0.0,
        h + extra,
    )
}

pub(crate) const BOSS: Generator = Generator {
    id: "boss",
    label_key: "part-boss",
    category: Category::Plastic,
    standard: "",
    summary: "Screw boss standing on the xy plane with a hole for a heat-set insert or a self-tapping screw, its sides drafted.",
    params: &[
        choice("size", "part-size", "M3", SMALL_SIZES),
        choice("fastener", "part-fastener", "insert", &["insert", "screw"]),
        length("outer", "part-outer-diameter", "8", 1.0, 200.0),
        length("height", "part-height", "10", 0.5, 500.0),
        angle("draft", "part-draft", "1", 0.0, 10.0),
    ],
    build: build_boss,
    calculate: None,
};

pub(crate) const RIB: Generator = Generator {
    id: "rib",
    label_key: "part-rib",
    category: Category::Plastic,
    standard: "",
    summary: "Stiffening rib along +y standing on the xy plane, its sides drafted; checks its thickness against the wall's.",
    params: &[
        length("length", "part-length", "40", 0.5, 5000.0),
        length("height", "part-height", "10", 0.2, 1000.0),
        length("thickness", "part-thickness", "1.2", 0.2, 100.0),
        angle("draft", "part-draft", "1", 0.0, 10.0),
        load("wall", "part-wall", "mm", "2", 0.2, 100.0),
    ],
    build: build_rib,
    calculate: Some(rib_calc),
};

pub(crate) const SNAP_HOOK: Generator = Generator {
    id: "snap_hook",
    label_key: "part-snap-hook",
    category: Category::Plastic,
    standard: "",
    summary: "Cantilever snap fit standing on the xy plane, its hook towards +x; the deflection the material allows and the forces.",
    params: &[
        length("length", "part-length", "15", 1.0, 500.0),
        length("thickness", "part-thickness", "1.6", 0.2, 50.0),
        length("width", "part-width", "6", 0.5, 500.0),
        length("hook", "part-hook", "1", 0.1, 50.0),
        angle("lead_in", "part-lead-in", "30", 10.0, 80.0),
        choice("material", "part-material", "pa6", MATERIAL_NAMES),
    ],
    build: build_snap,
    calculate: Some(snap_calc),
};

pub(crate) const VENT: Generator = Generator {
    id: "vent",
    label_key: "part-vent",
    category: Category::Plastic,
    standard: "",
    summary: "Vent grille: a plate on the xy plane with rounded slots along x; cut it from a wall or join it in an opening.",
    params: &[
        length("width", "part-width", "60", 2.0, 5000.0),
        length("height", "part-height", "40", 2.0, 5000.0),
        length("thickness", "part-thickness", "2", 0.2, 100.0),
        length("slot", "part-slot", "2.5", 0.2, 100.0),
        length("pitch", "part-pitch", "5", 0.5, 200.0),
        length("margin", "part-margin", "4", 0.0, 500.0),
    ],
    build: build_vent,
    calculate: None,
};

pub(crate) const LIP: Generator = Generator {
    id: "lip",
    label_key: "part-lip",
    category: Category::Plastic,
    standard: "",
    summary: "Lip on the inner half of a case's wall (join it to one half) or the groove that takes it (cut it from the other), centred on the origin.",
    params: &[
        choice("kind", "part-lip-kind", "lip", &["lip", "groove"]),
        length("length", "part-length", "80", 5.0, 5000.0),
        length("width", "part-width", "50", 5.0, 5000.0),
        length("wall", "part-wall", "2", 0.4, 50.0),
        length("height", "part-height", "2", 0.2, 50.0),
        length("clearance", "part-clearance", "0.2", 0.0, 5.0),
    ],
    build: build_lip,
    calculate: None,
};
