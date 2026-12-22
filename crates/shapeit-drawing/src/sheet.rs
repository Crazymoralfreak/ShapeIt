//! A sheet: frame, title block, views in first-angle places, dimensions.

use serde::{Deserialize, Serialize};

use crate::project::{Cut, Projected, hatch, project};
use crate::{Layer, P2, Prim, Sheet, Solid, View, font};

/// Sheet formats of ГОСТ 2.301.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    A4,
    #[default]
    A3,
    A2,
    A1,
    A0,
}

impl Format {
    pub const ALL: [Format; 5] = [Format::A4, Format::A3, Format::A2, Format::A1, Format::A0];

    pub fn name(self) -> &'static str {
        match self {
            Format::A4 => "A4",
            Format::A3 => "A3",
            Format::A2 => "A2",
            Format::A1 => "A1",
            Format::A0 => "A0",
        }
    }

    /// Width and height, mm: A4 stands upright, the rest lie.
    pub fn size(self) -> (f64, f64) {
        match self {
            Format::A4 => (210.0, 297.0),
            Format::A3 => (420.0, 297.0),
            Format::A2 => (594.0, 420.0),
            Format::A1 => (841.0, 594.0),
            Format::A0 => (1189.0, 841.0),
        }
    }
}

/// The scales of ГОСТ 2.302, largest first.
pub const SCALES: [f64; 22] = [
    100.0,
    50.0,
    40.0,
    20.0,
    10.0,
    5.0,
    4.0,
    2.5,
    2.0,
    1.0,
    0.5,
    0.4,
    0.25,
    0.2,
    0.1,
    1.0 / 15.0,
    0.05,
    0.04,
    0.025,
    0.02,
    1.0 / 75.0,
    0.01,
];

/// "2:1", "1:5".
pub fn scale_name(scale: f64) -> String {
    let trim = |v: f64| {
        let v = (v * 100.0).round() / 100.0;
        format!("{v}")
    };
    if scale >= 1.0 {
        format!("{}:1", trim(scale))
    } else {
        format!("1:{}", trim(1.0 / scale))
    }
}

/// What the title block says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Title {
    pub name: String,
    pub designation: String,
    pub material: String,
    pub author: String,
    pub checker: String,
    pub organisation: String,
    /// yyyy-mm-dd or as the person writes it.
    pub date: String,
}

/// A remark with a leader to a point of the model (PMI, plan Д-28).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub at: [f64; 3],
    pub text: String,
}

/// How a model is drawn. Kept with the document; the views follow it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spec {
    pub format: Format,
    /// None: the largest scale of the series that fits.
    pub scale: Option<f64>,
    pub views: Vec<View>,
    pub hidden: bool,
    /// The front view is a section through the middle.
    pub section: bool,
    pub dimensions: bool,
    pub title: Title,
    /// Technical requirements, written above the title block.
    pub requirements: Vec<String>,
    /// Remarks on the model, led out on the front view (PMI).
    pub notes: Vec<Note>,
    /// Parts of an assembly pulled apart: how much further from the middle
    /// each stands; 0: as built.
    pub explode: f64,
    /// Position numbers on the parts and the list of them.
    pub parts_list: bool,
    /// A floor plan: only what lies below this height is drawn.
    pub plan_at: Option<f64>,
}

/// One line of the parts list.
#[derive(Clone, Debug, PartialEq)]
pub struct PartRow {
    /// Where the balloon's leader starts, in the model.
    pub at: [f64; 3],
    pub position: usize,
    pub name: String,
    pub count: usize,
    pub material: String,
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            format: Format::A3,
            scale: None,
            views: vec![View::Front, View::Top, View::Left, View::Isometric],
            hidden: true,
            section: false,
            dimensions: true,
            title: Title::default(),
            requirements: Vec::new(),
            notes: Vec::new(),
            explode: 0.0,
            parts_list: false,
            plan_at: None,
        }
    }
}

const TITLE_WIDTH: f64 = 185.0;
const TITLE_HEIGHT: f64 = 55.0;
/// Room kept round a view for its dimensions, mm of paper.
const ROOM: f64 = 18.0;
const TEXT: f64 = 3.5;

fn number(v: f64) -> String {
    let v = (v * 100.0).round() / 100.0;
    format!("{v}").replace('.', ",")
}

/// The frame and the title block of form 1.
fn frame(sheet: &mut Sheet, spec: &Spec, scale: f64, mass_g: Option<f64>) {
    let (w, h) = (sheet.width, sheet.height);
    sheet.rect(Layer::Frame, [20.0, 5.0], [w - 5.0, h - 5.0]);
    let x = w - 5.0 - TITLE_WIDTH;
    let y = 5.0;
    let line = |s: &mut Sheet, layer, a: P2, b: P2| {
        s.line(layer, [x + a[0], y + a[1]], [x + b[0], y + b[1]]);
    };
    line(sheet, Layer::Frame, [0.0, 55.0], [185.0, 55.0]);
    line(sheet, Layer::Frame, [0.0, 0.0], [0.0, 55.0]);
    // Names and signatures on the left.
    for column in [7.0, 17.0, 40.0, 55.0, 65.0] {
        let from = if column == 7.0 { 30.0 } else { 0.0 };
        line(sheet, Layer::Frame, [column, from], [column, 55.0]);
    }
    for row in 1..11 {
        let layer = if row == 6 || row == 8 {
            Layer::Frame
        } else {
            Layer::Thin
        };
        #[allow(clippy::cast_precision_loss)]
        let at = f64::from(row as u8) * 5.0;
        line(sheet, layer, [0.0, at], [65.0, at]);
    }
    line(sheet, Layer::Frame, [65.0, 40.0], [185.0, 40.0]);
    line(sheet, Layer::Frame, [65.0, 15.0], [185.0, 15.0]);
    line(sheet, Layer::Frame, [135.0, 0.0], [135.0, 40.0]);
    line(sheet, Layer::Frame, [135.0, 35.0], [185.0, 35.0]);
    line(sheet, Layer::Frame, [135.0, 20.0], [185.0, 20.0]);
    for column in [150.0, 167.0] {
        line(sheet, Layer::Frame, [column, 20.0], [column, 40.0]);
    }
    let put = |s: &mut Sheet, at: P2, height: f64, room: f64, text: &str| {
        // Long words get smaller letters, not another cell.
        let fit = font::width(text, height);
        let height = if fit > room {
            height * room / fit
        } else {
            height
        };
        s.text([x + at[0], y + at[1]], height, 0.0, text);
    };
    let t = &spec.title;
    put(sheet, [68.0, 45.0], 7.0, 114.0, &t.designation);
    put(sheet, [68.0, 25.0], 5.0, 64.0, &t.name);
    put(sheet, [68.0, 5.0], 5.0, 64.0, &t.material);
    put(sheet, [138.0, 5.0], 5.0, 44.0, &t.organisation);
    for (label, row, who) in [
        ("Разраб.", 25.0, t.author.as_str()),
        ("Пров.", 20.0, t.checker.as_str()),
        ("Т.контр.", 15.0, ""),
        ("Н.контр.", 5.0, ""),
        ("Утв.", 0.0, ""),
    ] {
        put(sheet, [1.0, row + 1.2], 2.5, 15.0, label);
        put(sheet, [18.0, row + 1.2], 2.5, 21.0, who);
    }
    put(sheet, [56.0, 26.2], 2.0, 8.0, &t.date);
    put(sheet, [137.0, 36.2], 2.5, 12.0, "Лит.");
    put(sheet, [152.0, 36.2], 2.5, 14.0, "Масса");
    put(sheet, [169.0, 36.2], 2.5, 15.0, "Масштаб");
    if let Some(mass) = mass_g {
        let text = format!("{} кг", number(mass / 1000.0));
        put(sheet, [151.0, 26.0], 3.5, 15.0, &text);
    }
    put(sheet, [169.0, 26.0], 3.5, 15.0, &scale_name(scale));
    put(sheet, [137.0, 16.2], 2.5, 28.0, "Лист 1");
    put(sheet, [159.0, 16.2], 2.5, 24.0, "Листов 1");
    let mut at = y + TITLE_HEIGHT + 5.0;
    for (i, text) in spec.requirements.iter().enumerate().rev() {
        let text = format!("{}. {text}", i + 1);
        sheet.text([x + 2.0, at], TEXT, 0.0, &text);
        at += TEXT * 2.0;
    }
}

fn arrow(sheet: &mut Sheet, tip: P2, direction: P2) {
    let (dx, dy) = (direction[0], direction[1]);
    for side in [-1.0, 1.0] {
        let end = [
            tip[0] - dx * 3.0 + -dy * side * 0.6,
            tip[1] - dy * 3.0 + dx * side * 0.6,
        ];
        sheet.line(Layer::Thin, tip, end);
    }
}

/// A linear dimension between two points of the paper, its line `offset`
/// below (horizontal) or to the left (vertical).
fn dimension(sheet: &mut Sheet, a: P2, b: P2, offset: f64, vertical: bool, value: f64) {
    let off = |p: P2, by: f64| {
        if vertical {
            [p[0] - by, p[1]]
        } else {
            [p[0], p[1] - by]
        }
    };
    let (c, d) = (off(a, offset), off(b, offset));
    sheet.line(Layer::Thin, a, off(a, offset + 2.0));
    sheet.line(Layer::Thin, b, off(b, offset + 2.0));
    sheet.line(Layer::Thin, c, d);
    let direction = if vertical { [0.0, 1.0] } else { [1.0, 0.0] };
    arrow(sheet, d, direction);
    arrow(sheet, c, [-direction[0], -direction[1]]);
    let middle = [(c[0] + d[0]) / 2.0, (c[1] + d[1]) / 2.0];
    if vertical {
        sheet.text_centred(
            [middle[0] - 1.0, middle[1]],
            TEXT,
            std::f64::consts::FRAC_PI_2,
            &number(value),
        );
    } else {
        sheet.text_centred([middle[0], middle[1] + 1.0], TEXT, 0.0, &number(value));
    }
}

struct Placed {
    view: View,
    lines: Projected,
    /// Paper position of the view's lower left corner.
    at: P2,
}

impl Placed {
    fn paper(&self, p: P2, scale: f64) -> P2 {
        [
            self.at[0] + (p[0] - self.lines.min[0]) * scale,
            self.at[1] + (p[1] - self.lines.min[1]) * scale,
        ]
    }
}

fn extent(p: &Projected) -> (f64, f64) {
    (p.max[0] - p.min[0], p.max[1] - p.min[1])
}

/// Draws `solids` by `spec`, giving the sheet and the scale of its views.
/// `mass_g` goes into the title block.
pub fn compose(solids: &[Solid], spec: &Spec, mass_g: Option<f64>) -> (Sheet, f64) {
    compose_with(solids, spec, mass_g, &[])
}

/// Rows of the parts list are this tall, mm.
const ROW: f64 = 7.0;

/// The balloons on one view and the list above the title block.
fn parts_list(sheet: &mut Sheet, rows: &[PartRow], placed: &[Placed], scale: f64, taken: f64) {
    let view = placed
        .iter()
        .find(|p| p.view == View::Isometric)
        .or_else(|| placed.first());
    if let Some(view) = view {
        let (right, up, _) = view.view.axes();
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        for row in rows {
            let on = view.paper([dot(row.at, right), dot(row.at, up)], scale);
            let centre = [on[0] + 9.0, on[1] + 9.0];
            let k = std::f64::consts::FRAC_1_SQRT_2 * 4.0;
            sheet.line(Layer::Thin, on, [centre[0] - k, centre[1] - k]);
            sheet.items.push(crate::Item {
                layer: Layer::Thin,
                prim: Prim::Circle {
                    centre,
                    radius: 4.0,
                },
            });
            sheet.text_centred(
                [centre[0], centre[1] - 1.75],
                TEXT,
                0.0,
                &row.position.to_string(),
            );
        }
    }
    // The list: position, name, count, material; its head at the bottom.
    let x = sheet.width - 5.0 - TITLE_WIDTH;
    let columns = [0.0, 15.0, 100.0, 120.0, TITLE_WIDTH];
    let bottom = 5.0 + TITLE_HEIGHT + taken;
    let mut lines: Vec<[String; 4]> = vec![[
        "Поз.".to_owned(),
        "Наименование".to_owned(),
        "Кол.".to_owned(),
        "Материал".to_owned(),
    ]];
    lines.extend(rows.iter().map(|r| {
        [
            r.position.to_string(),
            r.name.clone(),
            r.count.to_string(),
            r.material.clone(),
        ]
    }));
    let top = bottom + lines.len() as f64 * ROW;
    for (i, cells) in lines.iter().enumerate() {
        let y = bottom + i as f64 * ROW;
        for (k, cell) in cells.iter().enumerate() {
            sheet.text_centred(
                [x + (columns[k] + columns[k + 1]) / 2.0, y + 1.75],
                TEXT,
                0.0,
                cell,
            );
        }
        sheet.line(Layer::Thin, [x, y + ROW], [x + TITLE_WIDTH, y + ROW]);
    }
    for c in columns {
        sheet.line(Layer::Frame, [x + c, bottom], [x + c, top]);
    }
}

/// [`compose`] with the parts list of an assembly.
pub fn compose_with(
    solids: &[Solid],
    spec: &Spec,
    mass_g: Option<f64>,
    rows: &[PartRow],
) -> (Sheet, f64) {
    let (width, height) = spec.format.size();
    let mut sheet = Sheet {
        width,
        height,
        items: Vec::new(),
    };
    let cut = spec.section.then(|| {
        let ys = solids.iter().flat_map(|s| s.points.iter().map(|p| p[1]));
        let (lo, hi) = ys.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        Cut { y: (lo + hi) / 2.0 }
    });
    let lines: Vec<(View, Projected)> = spec
        .views
        .iter()
        .map(|&v| {
            let cut = if v == View::Front { cut } else { None };
            (v, project(solids, v, cut))
        })
        .collect();
    let size_of = |view: View| {
        lines
            .iter()
            .find(|(v, _)| *v == view)
            .map_or((0.0, 0.0), |(_, p)| extent(p))
    };
    // First angle: front above top, left view right of front, the
    // isometric in the right column.
    let (front, top, left, iso) = (
        size_of(View::Front),
        size_of(View::Top),
        size_of(View::Left),
        size_of(View::Isometric),
    );
    let area_w = width - 25.0;
    let area_h = height - 10.0;
    // On A4 the block spans the width; on others views stay above it.
    let free_h = area_h - if width < 300.0 { TITLE_HEIGHT } else { 0.0 };
    let columns_w = front.0.max(top.0) + left.0 + iso.0 * 0.8;
    let columns_h = (front.1 + top.1).max(left.1.max(iso.1));
    let fit = ((area_w - ROOM * 4.0) / columns_w.max(1e-6))
        .min((free_h - ROOM * 3.0) / columns_h.max(1e-6));
    let scale = spec.scale.filter(|s| *s > 0.0).unwrap_or_else(|| {
        SCALES
            .iter()
            .copied()
            .find(|s| *s <= fit)
            .unwrap_or(SCALES[SCALES.len() - 1])
    });
    frame(&mut sheet, spec, scale, mass_g);

    let x_front = 20.0 + ROOM;
    let top_edge = height - 5.0 - ROOM / 2.0;
    let y_front = top_edge - front.1 * scale;
    let x_side = x_front + front.0.max(top.0) * scale + ROOM * 1.5;
    let placed: Vec<Placed> = lines
        .into_iter()
        .map(|(view, lines)| {
            let size = extent(&lines);
            let at = match view {
                View::Front => [x_front, y_front],
                View::Top => [x_front, y_front - ROOM * 1.5 - size.1 * scale],
                View::Left => [x_side, y_front],
                View::Isometric => [
                    (x_side + left.0 * scale + ROOM).min(width - 7.0 - size.0 * scale),
                    top_edge - size.1 * scale,
                ],
            };
            Placed { view, lines, at }
        })
        .collect();

    for view in &placed {
        let paper = |p: P2| view.paper(p, scale);
        for [a, b] in &view.lines.visible {
            sheet.line(Layer::Visible, paper(*a), paper(*b));
        }
        if spec.hidden && view.view != View::Isometric {
            for [a, b] in &view.lines.hidden {
                sheet.line(Layer::Hidden, paper(*a), paper(*b));
            }
        }
        if !view.lines.cut.is_empty() {
            let outline: Vec<[P2; 2]> = view
                .lines
                .cut
                .iter()
                .map(|[a, b]| [paper(*a), paper(*b)])
                .collect();
            for [a, b] in &outline {
                sheet.line(Layer::Visible, *a, *b);
            }
            for [a, b] in hatch(&outline, 3.0) {
                sheet.line(Layer::Thin, a, b);
            }
            let size = extent(&view.lines);
            sheet.text_centred(
                [
                    view.at[0] + size.0 * scale / 2.0,
                    view.at[1] + size.1 * scale + 3.0,
                ],
                5.0,
                0.0,
                "А-А",
            );
        }
        let mut diameters: Vec<f64> = Vec::new();
        for (centre, radius) in &view.lines.circles {
            let c = paper(*centre);
            let r = radius * scale;
            sheet.items.push(crate::Item {
                layer: Layer::Visible,
                prim: Prim::Circle {
                    centre: c,
                    radius: r,
                },
            });
            if view.view == View::Isometric {
                continue;
            }
            let reach = r + 2.0;
            sheet.line(Layer::Centre, [c[0] - reach, c[1]], [c[0] + reach, c[1]]);
            sheet.line(Layer::Centre, [c[0], c[1] - reach], [c[0], c[1] + reach]);
            let d = radius * 2.0;
            if spec.dimensions && diameters.iter().all(|x| (x - d).abs() > 1e-2) {
                diameters.push(d);
                // A leader out of the circle, up and to the right.
                let k = std::f64::consts::FRAC_1_SQRT_2;
                let on = [c[0] + r * k, c[1] + r * k];
                let bend = [on[0] + 6.0, on[1] + 6.0];
                let count = view
                    .lines
                    .circles
                    .iter()
                    .filter(|(_, x)| (x * 2.0 - d).abs() < 1e-2)
                    .count();
                let text = if count > 1 {
                    format!("{count}×⌀{}", number(d))
                } else {
                    format!("⌀{}", number(d))
                };
                sheet.line(Layer::Thin, on, bend);
                let end = [bend[0] + font::width(&text, TEXT) + 1.0, bend[1]];
                sheet.line(Layer::Thin, bend, end);
                arrow(&mut sheet, on, [-k, -k]);
                sheet.text([bend[0] + 0.5, bend[1] + 1.0], TEXT, 0.0, &text);
            }
        }
        if spec.dimensions && view.view != View::Isometric {
            let size = extent(&view.lines);
            let lo = view.at;
            let (w, h) = (size.0 * scale, size.1 * scale);
            // Each overall size once: width and height on the front view,
            // depth on the top view.
            if view.view == View::Front && size.0 > 0.0 {
                dimension(&mut sheet, lo, [lo[0] + w, lo[1]], 7.0, false, size.0);
                dimension(&mut sheet, lo, [lo[0], lo[1] + h], 7.0, true, size.1);
            }
            // Without a front view the width has nowhere else to stand.
            if view.view == View::Top && size.0 > 0.0 && !spec.views.contains(&View::Front) {
                dimension(&mut sheet, lo, [lo[0] + w, lo[1]], 7.0, false, size.0);
            }
            if view.view == View::Top && size.1 > 0.0 {
                dimension(&mut sheet, lo, [lo[0], lo[1] + h], 7.0, true, size.1);
            }
        }
        if view.view == View::Front {
            let (right, up, _) = view.view.axes();
            let dot = |p: [f64; 3], a: [f64; 3]| p[0] * a[0] + p[1] * a[1] + p[2] * a[2];
            for (i, note) in spec.notes.iter().enumerate() {
                let p = paper([dot(note.at, right), dot(note.at, up)]);
                #[allow(clippy::cast_precision_loss)]
                let lift = 8.0 + (i % 4) as f64 * 6.0;
                let bend = [p[0] + 8.0, p[1] + lift];
                sheet.line(Layer::Thin, p, bend);
                let end = [bend[0] + font::width(&note.text, TEXT) + 1.0, bend[1]];
                sheet.line(Layer::Thin, bend, end);
                sheet.text([bend[0] + 0.5, bend[1] + 1.0], TEXT, 0.0, &note.text);
            }
        }
    }
    if !rows.is_empty() {
        let written = spec.requirements.len() as f64 * ROW;
        parts_list(&mut sheet, rows, &placed, scale, written + 4.0);
    }
    (sheet, scale)
}
