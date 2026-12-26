//! Machining of the built model (plan phase 15): the mesh the toolpaths are
//! made from and the route card (маршрутная карта, ГОСТ 3.1118).

use shapeit_cam::{Job, Mesh, Operation, Simulation, Toolpath, Warning};
use shapeit_drawing::{Layer, Sheet, font};
use shapeit_io::Element;

use crate::model::Document;
use crate::regen::Bodies;

/// Tolerance of the mesh the toolpaths are made from, mm.
const TOLERANCE: f64 = 0.02;

/// All the bodies as one mesh.
pub fn part_mesh(bodies: &Bodies) -> Mesh {
    let mut out = Mesh::default();
    for body in bodies.values() {
        let mesh = body.mesh(TOLERANCE);
        let base = u32::try_from(out.points.len()).unwrap_or(u32::MAX);
        out.points
            .extend(mesh.positions.iter().map(|p| p.map(f64::from)));
        out.triangles.extend(
            mesh.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| t.map(|i| i.saturating_add(base))),
        );
    }
    out
}

/// The toolpaths, what to watch out for, and the simulation of cutting
/// them.
pub struct Machined {
    pub part: Mesh,
    pub paths: Vec<Toolpath>,
    pub warnings: Vec<Warning>,
    pub simulation: Simulation,
}

impl Machined {
    pub fn gcode(&self, job: &Job) -> String {
        shapeit_cam::gcode(&job.post, job.origin, &job.stock(&self.part), &self.paths)
    }
}

/// Points along a sketch element, close enough for engraving.
fn polyline(element: &Element) -> Vec<[f64; 2]> {
    let turn = |from: f64, to: f64, at: &dyn Fn(f64) -> [f64; 2]| {
        let n = ((to - from).abs() / 3.0_f64.to_radians()).ceil().max(1.0) as usize;
        (0..=n)
            .map(|i| at(from + (to - from) * i as f64 / n as f64))
            .collect::<Vec<_>>()
    };
    let full = std::f64::consts::TAU;
    match element {
        Element::Line { a, b } => vec![*a, *b],
        Element::Arc {
            center,
            radius,
            start,
            end,
        } => {
            let (from, mut to) = (start.to_radians(), end.to_radians());
            while to <= from {
                to += full;
            }
            turn(from, to, &|t| {
                [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
            })
        }
        Element::Circle { center, radius } => turn(0.0, full, &|t| {
            [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
        }),
        Element::Ellipse {
            center,
            major,
            ratio,
        } => turn(0.0, full, &|t| {
            [
                center[0] + major[0] * t.cos() - major[1] * ratio * t.sin(),
                center[1] + major[1] * t.cos() + major[0] * ratio * t.sin(),
            ]
        }),
        Element::Polyline { points, closed } | Element::Smooth { points, closed } => {
            let mut out = points.clone();
            if *closed {
                out.extend(points.first().copied());
            }
            out
        }
    }
}

/// The curves of every sketch drawn on a level plane, seen from above.
pub fn engraving_lines(document: &Document) -> Vec<Vec<[f64; 2]>> {
    document
        .steps
        .iter()
        .filter(|s| !s.suppressed)
        .filter_map(|s| match &s.operation {
            crate::model::Operation::Sketch { sketch } => Some(sketch),
            _ => None,
        })
        .flat_map(|sketch| {
            let plane = &sketch.plane;
            let (x, y) = (plane.x_axis, plane.y_axis);
            let level = x[2].abs() < 1e-6 && y[2].abs() < 1e-6;
            let drawing = if level {
                shapeit_io::Drawing::from_sketch(sketch)
            } else {
                shapeit_io::Drawing::default()
            };
            drawing
                .elements
                .iter()
                .map(|e| {
                    polyline(e)
                        .into_iter()
                        .map(|p| [0, 1].map(|i| plane.origin[i] + p[0] * x[i] + p[1] * y[i]))
                        .collect()
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Cuts the job in the simulation. An engraving with no lines of its own
/// follows the sketches.
pub fn machine(document: &Document, bodies: &Bodies, job: &Job) -> Result<Machined, String> {
    let mut job = job.clone();
    for operation in &mut job.operations {
        if let Operation::Engrave { lines, .. } = operation
            && lines.is_empty()
        {
            *lines = engraving_lines(document);
        }
    }
    let job = &job;
    let part = part_mesh(bodies);
    let (paths, warnings) = shapeit_cam::toolpaths(job, &part)?;
    let simulation = shapeit_cam::simulate(job, &part, &paths);
    Ok(Machined {
        part,
        paths,
        warnings,
        simulation,
    })
}

/// One line of the route card.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteRow {
    /// 005, 010 … in steps of five.
    pub number: String,
    pub name: String,
    pub content: String,
    pub equipment: String,
    pub minutes: f64,
}

fn operation_text(job: &Job, operation: &Operation) -> String {
    let tool = job.tool(operation.tool());
    let diameter = tool.map_or(0.0, |t| t.diameter);
    match operation {
        Operation::Face { .. } => format!("Торцевать поверхность, фреза ⌀{diameter}"),
        Operation::Contour { tabs: 0, .. } => format!("Фрезеровать контур, фреза ⌀{diameter}"),
        Operation::Contour { tabs, .. } => {
            format!("Фрезеровать контур с {tabs} перемычками, фреза ⌀{diameter}")
        }
        Operation::Pocket { .. } => format!("Фрезеровать карманы и отверстия, фреза ⌀{diameter}"),
        Operation::Drill { .. } => format!("Сверлить отверстия ⌀{diameter}"),
        Operation::Engrave { depth, .. } => format!("Гравировать на глубину {depth} мм"),
    }
}

/// The route: cutting the blank, the machine, the work by hand, the check.
pub fn route(job: &Job, machined: &Machined) -> Vec<RouteRow> {
    let stock = job.stock(&machined.part);
    let size: [f64; 3] = std::array::from_fn(|i| stock.max[i] - stock.min[i]);
    let mut rows = vec![(
        "Заготовительная".to_owned(),
        format!(
            "Отрезать заготовку {:.0} × {:.0} × {:.0} мм",
            size[0], size[1], size[2]
        ),
        String::new(),
        0.0,
    )];
    if !machined.paths.is_empty() {
        let content: Vec<String> = machined
            .paths
            .iter()
            .filter_map(|p| job.operations.get(p.operation))
            .map(|o| operation_text(job, o))
            .collect();
        rows.push((
            "Фрезерная с ЧПУ".to_owned(),
            content.join(". "),
            format!("Фрезерный станок с ЧПУ ({})", job.post.name()),
            machined.simulation.minutes,
        ));
    }
    rows.extend(job.manual.iter().map(|m| {
        (
            m.name.clone(),
            m.content.clone(),
            m.equipment.clone(),
            m.minutes,
        )
    }));
    rows.push((
        "Контрольная".to_owned(),
        "Проверить размеры по чертежу".to_owned(),
        "Штангенциркуль".to_owned(),
        0.0,
    ));
    rows.into_iter()
        .enumerate()
        .map(|(i, (name, content, equipment, minutes))| RouteRow {
            number: format!("{:03}", (i + 1) * 5),
            name,
            content,
            equipment,
            minutes,
        })
        .collect()
}

/// The route as a table for CSV and XLSX.
pub fn route_grid(rows: &[RouteRow]) -> Vec<Vec<String>> {
    let head = [
        "Опер.",
        "Наименование операции",
        "Содержание",
        "Оборудование",
        "Тшт, мин",
    ];
    let mut out = vec![head.map(str::to_owned).to_vec()];
    out.extend(rows.iter().map(|r| {
        vec![
            r.number.clone(),
            r.name.clone(),
            r.content.clone(),
            r.equipment.clone(),
            if r.minutes > 0.0 {
                format!("{:.1}", r.minutes)
            } else {
                String::new()
            },
        ]
    }));
    out
}

/// The text cut into lines no wider than `width` mm.
fn wrap(text: &str, height: f64, width: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && font::width(&longer, height) > width {
            lines.push(std::mem::replace(&mut line, word.to_owned()));
        } else {
            line = longer;
        }
    }
    lines.push(line);
    lines
}

/// The route card on landscape A4 sheets.
pub fn route_sheets(
    document: &Document,
    bodies: &Bodies,
    machined: &Machined,
    job: &Job,
) -> Vec<Sheet> {
    const W: f64 = 297.0;
    const H: f64 = 210.0;
    const TEXT: f64 = 3.0;
    const LINE: f64 = 4.5;
    // Where the columns of the table start and end.
    const COLUMNS: [f64; 6] = [20.0, 34.0, 78.0, 200.0, 270.0, 292.0];
    let rows = route(job, machined);
    let title = document
        .drawing
        .as_ref()
        .map(|d| d.title.clone())
        .unwrap_or_default();
    // The mass of the part in the material of its first body, kg.
    let mass = bodies
        .iter()
        .map(|(id, body)| {
            let volume = body.mass_properties(0.01).volume;
            document.material_of(*id).mass(volume)
        })
        .sum::<f64>()
        / 1000.0;
    let grid = route_grid(&rows);
    let mut sheets: Vec<Sheet> = Vec::new();
    let mut y = 0.0;
    for row in grid.iter().skip(1) {
        let cells: Vec<Vec<String>> = row
            .iter()
            .enumerate()
            .map(|(i, cell)| wrap(cell, TEXT, COLUMNS[i + 1] - COLUMNS[i] - 2.0))
            .collect();
        let height = cells.iter().map(Vec::len).max().unwrap_or(1) as f64 * LINE + 2.0;
        if sheets.is_empty() || y - height < 10.0 {
            let mut sheet = Sheet {
                width: W,
                height: H,
                items: Vec::new(),
            };
            let border = [[20.0, 5.0], [292.0, 5.0], [292.0, 205.0], [20.0, 205.0]];
            for k in 0..4 {
                sheet.line(Layer::Frame, border[k], border[(k + 1) % 4]);
            }
            sheet.text([23.0, 197.0], 5.0, 0.0, "МАРШРУТНАЯ КАРТА  ГОСТ 3.1118-82");
            let info = [
                format!("Наименование: {}", title.name),
                format!("Обозначение: {}", title.designation),
                format!("Материал: {}", title.material),
                format!(
                    "Масса детали: {mass:.3} кг     Разработал: {}",
                    title.author
                ),
            ];
            for (k, text) in info.iter().enumerate() {
                sheet.text([23.0, 189.0 - k as f64 * LINE], TEXT, 0.0, text);
            }
            y = 170.0;
            sheet.line(Layer::Frame, [20.0, y], [292.0, y]);
            for (i, head) in grid[0].iter().enumerate() {
                sheet.text([COLUMNS[i] + 1.0, y - 5.0], TEXT, 0.0, head);
            }
            y -= 8.0;
            sheet.line(Layer::Frame, [20.0, y], [292.0, y]);
            sheets.push(sheet);
        }
        let Some(sheet) = sheets.last_mut() else {
            break;
        };
        for (i, lines) in cells.iter().enumerate() {
            for (k, text) in lines.iter().enumerate() {
                let at = [COLUMNS[i] + 1.0, y - LINE * (k as f64 + 1.0)];
                sheet.text(at, TEXT, 0.0, text);
            }
        }
        for x in &COLUMNS[1..5] {
            sheet.line(Layer::Thin, [*x, y], [*x, y - height]);
        }
        y -= height;
        sheet.line(Layer::Thin, [20.0, y], [292.0, y]);
    }
    sheets
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::regen::Model;
    use serde_json::{Value, json};
    use shapeit_cam::{ManualStep, Tool, ToolKind, check_gcode};

    fn run(document: &mut Document, name: &str, args: Value) {
        let command = crate::commands::command(document, name, &args).unwrap();
        document.push(command.operation);
    }

    /// A plate 60 × 40 × 10 with a pocket 30 × 20 × 5 and a hole ⌀5.
    fn plate() -> (Document, Bodies) {
        let mut d = Document::default();
        run(&mut d, "model.box", json!({"size": [60, 40, 10]}));
        run(
            &mut d,
            "model.box",
            json!({"size": [30, 20, 10], "at": [8, 10, 5]}),
        );
        run(
            &mut d,
            "model.subtract",
            json!({"target": "b1", "tools": ["b2"]}),
        );
        run(
            &mut d,
            "model.cylinder",
            json!({"radius": 2.5, "height": 20, "at": [50, 20, -5]}),
        );
        run(
            &mut d,
            "model.subtract",
            json!({"target": "b1", "tools": ["b4"]}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        assert!(model.states().iter().all(|s| s.error.is_none()));
        let bodies = model.bodies();
        (d, bodies)
    }

    fn job() -> Job {
        Job {
            margin: 4.0,
            operations: vec![
                Operation::Face { tool: 1 },
                Operation::Drill { tool: 3 },
                Operation::Pocket { tool: 2 },
                Operation::Contour { tool: 1, tabs: 0 },
            ],
            ..Job::default()
        }
    }

    #[test]
    fn the_reference_plate_is_machined_without_gouging_it() {
        let (d, bodies) = plate();
        let job = job();
        let machined = machine(&d, &bodies, &job).unwrap();
        assert_eq!(machined.paths.len(), 4, "{:?}", machined.warnings);
        let s = &machined.simulation;
        assert!(s.gouged < 5.0, "gouged {}", s.gouged);
        assert_eq!(s.collisions, 0);
        assert!(s.minutes > 1.0 && s.minutes < 600.0, "{}", s.minutes);
        // The top millimetre of the block, the pocket, the hole and the
        // 4 mm of stock around the plate, which the 6 mm cutter clears.
        let face = 68.0 * 48.0 * 1.0;
        let pocket = 30.0 * 20.0 * 5.0;
        let hole = std::f64::consts::PI * 2.5 * 2.5 * 10.0;
        let ring = (2.0 * (60.0 + 40.0) * 4.0 + std::f64::consts::PI * 16.0) * 10.0;
        let expected = face + pocket + hole + ring;
        let off = (s.removed - expected) / expected;
        // Corners of the pocket keep the radius of the tool.
        assert!(off.abs() < 0.04, "{} against {expected}", s.removed);
        for post in shapeit_cam::Post::BUILT_IN {
            let program = shapeit_cam::gcode(
                &post,
                job.origin,
                &job.stock(&machined.part),
                &machined.paths,
            );
            check_gcode(&program).unwrap();
            assert!(
                program.contains("G1 ") && program.ends_with('\n'),
                "{}",
                post.name()
            );
        }
    }

    #[test]
    fn a_tool_too_big_for_the_pocket_and_an_undercut_are_told() {
        let (mut d, bodies) = plate();
        let wide = Job {
            tools: vec![Tool::new(9, ToolKind::EndMill, 25.0)],
            operations: vec![Operation::Pocket { tool: 9 }],
            ..Job::default()
        };
        let machined = machine(&d, &bodies, &wide).unwrap();
        assert!(machined.paths.is_empty());
        assert!(
            machined
                .warnings
                .contains(&Warning::Narrow { operation: 0 })
        );
        assert!(
            machine(
                &d,
                &bodies,
                &Job {
                    operations: Vec::new(),
                    ..job()
                }
            )
            .is_err()
        );

        // A shelf over empty space cannot be reached from above.
        run(
            &mut d,
            "model.box",
            json!({"size": [5, 5, 5], "at": [100, 0, 0]}),
        );
        run(
            &mut d,
            "model.box",
            json!({"size": [20, 5, 5], "at": [100, 0, 5]}),
        );
        run(
            &mut d,
            "model.union",
            json!({"target": "b6", "tools": ["b7"]}),
        );
        let mut model = Model::new();
        model.rebuild_all(&d);
        let machined = machine(&d, &model.bodies(), &job()).unwrap();
        assert!(machined.warnings.contains(&Warning::Undercut));
    }

    #[test]
    fn the_route_card_lists_the_blank_the_machine_and_the_handwork() {
        let (mut d, bodies) = plate();
        let mut job = job();
        job.manual.push(ManualStep {
            name: "Слесарная".into(),
            content: "Снять заусенцы и притупить острые кромки по всему контуру детали".into(),
            equipment: "Верстак".into(),
            minutes: 3.0,
        });
        let mut spec = shapeit_drawing::Spec::default();
        spec.title.name = "Плита".into();
        d.drawing = Some(spec);
        d.machining = Some(job.clone());
        let machined = machine(&d, &bodies, &job).unwrap();
        let rows = route(&job, &machined);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Заготовительная",
                "Фрезерная с ЧПУ",
                "Слесарная",
                "Контрольная"
            ]
        );
        assert_eq!(rows[1].number, "010");
        assert!(
            rows[0].content.contains("68 × 48 × 11"),
            "{}",
            rows[0].content
        );
        let sheets = route_sheets(&d, &bodies, &machined, &job);
        assert_eq!(sheets.len(), 1);
        assert!(shapeit_drawing::pdf_pages(&sheets).starts_with(b"%PDF"));
        // The job travels with the document.
        let text = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&text).unwrap();
        assert_eq!(back.machining, Some(job));
    }

    #[test]
    fn engraving_follows_the_sketches_on_level_planes() {
        let (mut d, bodies) = plate();
        run(&mut d, "sketch.new", json!({"plane": "xy"}));
        let sketch = format!("s{}", d.steps.last().unwrap().id.0);
        let circle = json!({"sketch": sketch, "center": [15, 20], "radius": 4});
        let made = crate::commands::command(&d, "sketch.circle", &circle).unwrap();
        let id = made.replaces.unwrap();
        let step = d.steps.iter_mut().find(|s| s.id == id).unwrap();
        step.operation = made.operation;
        let lines = engraving_lines(&d);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].len() > 100);
        let job = Job {
            operations: vec![Operation::Engrave {
                tool: 4,
                lines: Vec::new(),
                depth: 0.3,
            }],
            ..job()
        };
        let machined = machine(&d, &bodies, &job).unwrap();
        assert_eq!(machined.paths.len(), 1);
    }
}
