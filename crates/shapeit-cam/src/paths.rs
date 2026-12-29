//! The moves of each operation.

use serde::Serialize;

use crate::field::{Field, Grid, Mesh, P2, Segment};
use crate::{Job, Operation, Stock, Tool};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum MoveKind {
    Rapid,
    Plunge,
    Cut,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub kind: MoveKind,
    pub to: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toolpath {
    /// Index of the operation in the job.
    pub operation: usize,
    pub tool: Tool,
    pub moves: Vec<Move>,
}

/// What a person should know before cutting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Warning {
    /// Something in a pocket is narrower than the tool.
    Narrow { operation: usize },
    /// The operation found nothing to cut.
    Empty { operation: usize },
    /// The cut goes deeper than the flutes of the tool.
    TooDeep { operation: usize },
    /// The part hides material under itself: it cannot be reached from
    /// above.
    Undercut,
}

/// The heights of the passes below `top`, down to `bottom`: by `step`, and
/// at every floor between.
fn depths(top: f64, bottom: f64, step: f64, floors: &[f64]) -> Vec<f64> {
    let mut out = Vec::new();
    let mut at = top;
    let mut stops: Vec<f64> = floors
        .iter()
        .copied()
        .filter(|f| *f < top - 1e-3 && *f > bottom + 1e-3)
        .collect();
    stops.push(bottom);
    stops.sort_by(|a, b| b.total_cmp(a));
    for stop in stops {
        let span = at - stop;
        if span <= 1e-6 {
            continue;
        }
        let n = (span / step - 1e-9).ceil().max(1.0);
        for k in 1..=(n as usize) {
            out.push(at - span * k as f64 / n);
        }
        at = stop;
    }
    out
}

struct Path {
    moves: Vec<Move>,
    safe: f64,
}

impl Path {
    fn rapid_to(&mut self, p: P2) {
        if let Some(last) = self.moves.last().map(|m| m.to) {
            self.moves.push(Move {
                kind: MoveKind::Rapid,
                to: [last[0], last[1], self.safe],
            });
        }
        self.moves.push(Move {
            kind: MoveKind::Rapid,
            to: [p[0], p[1], self.safe],
        });
    }

    fn plunge(&mut self, p: P2, z: f64) {
        self.moves.push(Move {
            kind: MoveKind::Plunge,
            to: [p[0], p[1], z],
        });
    }

    fn cut(&mut self, p: P2, z: f64) {
        self.moves.push(Move {
            kind: MoveKind::Cut,
            to: [p[0], p[1], z],
        });
    }

    fn finish(mut self) -> Vec<Move> {
        if let Some(last) = self.moves.last().map(|m| m.to) {
            self.moves.push(Move {
                kind: MoveKind::Rapid,
                to: [last[0], last[1], self.safe],
            });
        }
        self.moves
    }
}

/// How fine the grid is for a part this big with this tool.
pub(crate) fn resolution(stock: &Stock, radius: f64) -> f64 {
    let size = (stock.max[0] - stock.min[0]).max(stock.max[1] - stock.min[1]);
    (size / 600.0).max(0.05).min(radius / 3.0).max(0.05)
}

fn grid(stock: &Stock, radius: f64) -> Grid {
    let step = resolution(stock, radius);
    let room = radius + 3.0 * step;
    Grid::over(
        [stock.min[0] - room, stock.min[1] - room],
        [stock.max[0] + room, stock.max[1] + room],
        step,
    )
}

/// The cross-section just above the height `z`: what the tool must stay
/// clear of when its tip is there.
fn section_at(part: &Mesh, z: f64) -> Vec<Segment> {
    let (lo, hi) = part.bounds();
    part.section((z + 2e-3).clamp(lo[2] + 2e-3, hi[2] - 2e-3))
}

/// Lines of the tool centre around the outside, entered along a ramp, with
/// bridges on the last passes.
fn contour(path: &mut Path, part: &Mesh, stock: &Stock, tool: &Tool, tabs: u32, levels: &[f64]) {
    let radius = tool.diameter / 2.0;
    let grid = grid(stock, radius);
    let bottom = stock.min[2];
    let height = (part.bounds().1[2] - bottom).min(2.0);
    let mut above = stock.max[2];
    for &z in levels {
        let field = Field::new(grid, &section_at(part, z));
        let regions = field.regions();
        for line in field.contours(radius) {
            let (x, y) = grid.nearest(line[0]);
            if regions[y * grid.nx + x] != 1 {
                continue;
            }
            if tabs == 0 || z >= bottom + height - 1e-6 {
                ramp(path, &line, above, z);
            } else {
                let tabs = Tabs {
                    count: tabs,
                    over: bottom + height,
                    width: tool.diameter + 3.0,
                };
                around_with_tabs(path, &line, above, z, &tabs);
            }
        }
        above = z;
    }
}

/// The bridges that hold the part: how many, how high their tops lie and how
/// long each is.
struct Tabs {
    count: u32,
    over: f64,
    width: f64,
}

/// Down from `from` to `z` along the line as [`ramp`] does, then once
/// round it, never below the top of a tab where one stands.
fn around_with_tabs(path: &mut Path, line: &[P2], from: f64, z: f64, tabs: &Tabs) {
    let mut closed = line.to_vec();
    closed.extend(line.first().copied());
    let length: f64 = closed
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let Some(first) = closed.first().copied() else {
        return;
    };
    if length <= 1e-6 {
        return;
    }
    let spacing = length / f64::from(tabs.count);
    let in_tab = |s: f64| (s % spacing - spacing / 2.0).abs() < tabs.width / 2.0;
    let run = ((from - z).max(0.0) * 15.0).max(1e-6);
    path.rapid_to(first);
    path.plunge(first, from);
    let mut s = 0.0;
    let mut high = false;
    let mut last = (first, from);
    // The ramp, and a whole turn after it so no slope is left behind.
    'turns: loop {
        for w in closed.windows(2) {
            let (a, b) = (w[0], w[1]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            let n = (l / 0.5).ceil().max(1.0) as usize;
            for k in 1..=n {
                let f = k as f64 / n as f64;
                let p = [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])];
                s += l / n as f64;
                let down = from + (z - from) * (s / run).min(1.0);
                let lifted = in_tab(s) && down < tabs.over;
                let deep = if lifted { tabs.over } else { down };
                if lifted != high {
                    // Straight up or down at the end of the last stretch.
                    path.cut(last.0, if lifted { tabs.over } else { last.1 });
                    high = lifted;
                }
                path.cut(p, deep);
                last = (p, down);
                if s >= run + length {
                    break 'turns;
                }
            }
        }
    }
}

/// Every enclosed region is cleared from its middle outwards in one
/// unbroken cut where it can be: down along a ramp, round in a spiral that
/// opens from ring to ring, and once along the wall. Where the rings part,
/// the tool stays down if the straight way over is clear.
fn pocket(path: &mut Path, part: &Mesh, stock: &Stock, tool: &Tool, levels: &[f64]) -> bool {
    let radius = tool.diameter / 2.0;
    let grid = grid(stock, radius);
    let mut narrow = false;
    let mut above = stock.max[2];
    for &z in levels {
        let field = Field::new(grid, &section_at(part, z));
        let regions = field.regions();
        let count = regions.iter().copied().max().unwrap_or(0);
        let mut deepest = vec![0.0f64; count as usize + 1];
        for (r, v) in regions.iter().zip(&field.values) {
            deepest[*r as usize] = deepest[*r as usize].max(*v);
        }
        narrow |= deepest.iter().skip(2).any(|d| *d < radius - grid.step);
        let widest = deepest.iter().skip(2).copied().fold(0.0, f64::max);
        let step = tool.diameter * tool.stepover;
        let mut distances = Vec::new();
        let mut d = radius;
        while d < widest {
            distances.push(d);
            d += step;
        }
        // The rings of each region, inner ones first.
        let mut rings: Vec<Vec<Vec<P2>>> = vec![Vec::new(); count as usize + 1];
        for d in distances.into_iter().rev() {
            for line in field.contours(d) {
                let (x, y) = grid.nearest(line[0]);
                let region = regions[y * grid.nx + x] as usize;
                if region >= 2 && line.len() > 2 {
                    rings[region].push(line);
                }
            }
        }
        // May the tool go straight from `a` to `b` at this depth?
        let clear = |a: P2, b: P2| {
            let far = (b[0] - a[0]).hypot(b[1] - a[1]);
            let n = (far / grid.step).ceil().max(1.0) as usize;
            (0..=n).all(|k| {
                let t = k as f64 / n as f64;
                let at = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                field.sample(at) >= radius - grid.step
            })
        };
        for of_region in rings.iter().filter(|r| !r.is_empty()) {
            let mut here: Option<P2> = None;
            let mut before: &[P2] = &[];
            for ring in of_region {
                let Some(mut at) = here else {
                    ramp(path, ring, above, z);
                    here = ring.first().copied();
                    before = ring;
                    continue;
                };
                let ring_from = from_nearest(ring, at);
                let opened = spiral(before, &ring_from);
                if opened.windows(2).all(|w| clear(w[0], w[1]))
                    && opened.first().is_some_and(|p| clear(at, *p))
                {
                    for p in &opened {
                        path.cut(*p, z);
                    }
                    for p in ring_from.iter().chain(ring_from.first()) {
                        path.cut(*p, z);
                    }
                    at = ring_from[0];
                } else if clear(at, ring_from[0]) {
                    for p in ring_from.iter().chain(ring_from.first()) {
                        path.cut(*p, z);
                    }
                    at = ring_from[0];
                } else {
                    ramp(path, ring, above, z);
                    at = ring[0];
                }
                here = Some(at);
                before = ring;
            }
        }
        above = z;
    }
    narrow
}

/// Down from `from` to `z` going round the ring, no steeper than one in
/// fifteen, then once round it at `z`.
fn ramp(path: &mut Path, ring: &[P2], from: f64, z: f64) {
    let Some(first) = ring.first().copied() else {
        return;
    };
    path.rapid_to(first);
    path.plunge(first, from);
    let needed = (from - z).max(0.0) * 15.0;
    let around: f64 = (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            (b[0] - a[0]).hypot(b[1] - a[1])
        })
        .sum();
    let run = needed.max(1e-6);
    let mut gone = 0.0;
    let mut at = first;
    let mut i = 1;
    while gone < run && around > 1e-6 {
        let next = ring[i % ring.len()];
        gone += (next[0] - at[0]).hypot(next[1] - at[1]);
        let t = (gone / run).min(1.0);
        path.cut(next, from + (z - from) * t);
        at = next;
        i += 1;
    }
    // The rest of the turn and the whole of one more, level.
    let last = i + ring.len() - (i - 1) % ring.len();
    for k in i..=last {
        path.cut(ring[k % ring.len()], z);
    }
}

/// The ring, begun at its point nearest to `p`.
fn from_nearest(ring: &[P2], p: P2) -> Vec<P2> {
    let far = |q: &P2| (q[0] - p[0]).hypot(q[1] - p[1]);
    let start = (0..ring.len())
        .min_by(|a, b| far(&ring[*a]).total_cmp(&far(&ring[*b])))
        .unwrap_or(0);
    ring[start..]
        .iter()
        .chain(&ring[..start])
        .copied()
        .collect()
}

/// One turn that leaves the inner ring and arrives at the outer one: every
/// point of the outer is approached by as much as the turn has gone round.
fn spiral(inner: &[P2], outer: &[P2]) -> Vec<P2> {
    let mut lengths = vec![0.0];
    for w in outer.windows(2) {
        let last = lengths.last().copied().unwrap_or(0.0);
        lengths.push(last + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let whole = lengths.last().copied().unwrap_or(0.0).max(1e-9);
    outer
        .iter()
        .zip(lengths)
        .filter_map(|(p, gone)| {
            let q = from_nearest(inner, *p).first().copied()?;
            let t = gone / whole;
            Some([q[0] + t * (p[0] - q[0]), q[1] + t * (p[1] - q[1])])
        })
        .collect()
}

/// The round holes in the section, as centre and diameter.
fn holes(section: &[Segment], field: &Field) -> Vec<(P2, f64)> {
    // The ends of a section already meet exactly.
    let near = |a: P2, b: P2| a == b;
    let mut left: Vec<Segment> = section.to_vec();
    let mut out = Vec::new();
    while let Some([start, mut end]) = left.pop() {
        let mut points = vec![start, end];
        while !near(start, end) {
            let Some(i) = left.iter().position(|s| near(s[0], end) || near(s[1], end)) else {
                break;
            };
            let s = left.swap_remove(i);
            end = if near(s[0], end) { s[1] } else { s[0] };
            points.push(end);
        }
        if points.len() < 7 || !near(start, end) {
            continue;
        }
        // The middle of the line, not of its points: they bunch up.
        let mut length = 0.0;
        let mut centre = [0.0, 0.0];
        for w in points.windows(2) {
            let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            length += l;
            centre[0] += (w[0][0] + w[1][0]) / 2.0 * l;
            centre[1] += (w[0][1] + w[1][1]) / 2.0 * l;
        }
        if length <= 0.0 {
            continue;
        }
        let centre = [centre[0] / length, centre[1] / length];
        // The middles of the pieces too: the corners of a rectangle all
        // lie on one circle.
        let radii: Vec<f64> = points
            .windows(2)
            .flat_map(|w| [w[0], [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0]])
            .map(|p| (p[0] - centre[0]).hypot(p[1] - centre[1]))
            .collect();
        let mean = radii.iter().sum::<f64>() / radii.len() as f64;
        let round = radii.iter().all(|r| (r - mean).abs() < 0.02 + mean * 0.01);
        // A hole, not a boss: its middle is empty.
        if round && field.sample(centre) > 0.0 {
            out.push((centre, mean * 2.0));
        }
    }
    out.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]).then(a.0[1].total_cmp(&b.0[1])));
    out
}

fn drill(path: &mut Path, part: &Mesh, stock: &Stock, tool: &Tool) {
    let top = part.bounds().1[2];
    let grid = grid(stock, tool.diameter / 2.0);
    let floors = part.floors();
    let section = section_at(part, top - 4e-3);
    let field = Field::new(grid, &section);
    for (centre, diameter) in holes(&section, &field) {
        if (diameter - tool.diameter).abs() > 0.15 {
            continue;
        }
        // Down to the first floor under the hole, or through.
        let mut bottom = stock.min[2];
        for &z in floors.iter().filter(|z| **z < top - 1e-3) {
            let here = Field::new(grid, &section_at(part, z - 4e-3));
            if here.sample(centre) < 0.0 {
                bottom = z;
                break;
            }
        }
        path.rapid_to(centre);
        let mut reached = stock.max[2];
        while reached > bottom + 1e-6 {
            let next = (reached - tool.stepdown).max(bottom);
            path.plunge(centre, next);
            path.moves.push(Move {
                kind: MoveKind::Rapid,
                to: [centre[0], centre[1], path.safe],
            });
            reached = next;
            if reached > bottom + 1e-6 {
                path.moves.push(Move {
                    kind: MoveKind::Rapid,
                    to: [centre[0], centre[1], reached + 0.5],
                });
            }
        }
    }
}

fn face(path: &mut Path, stock: &Stock, tool: &Tool, top: f64) {
    let radius = tool.diameter / 2.0;
    let step = tool.diameter * tool.stepover.max(0.5);
    for z in depths(stock.max[2], top, tool.stepdown, &[]) {
        let mut y = stock.min[1] + radius * 0.5;
        let mut right = true;
        let (west, east) = (stock.min[0] - radius, stock.max[0] + radius);
        let start = [west, y];
        path.rapid_to(start);
        path.plunge(start, z);
        loop {
            let (from, to) = if right { (west, east) } else { (east, west) };
            path.cut([from, y], z);
            path.cut([to, y], z);
            if y >= stock.max[1] - radius * 0.5 {
                break;
            }
            y = (y + step).min(stock.max[1] - radius * 0.5);
            right = !right;
        }
    }
}

/// Whether some of the part is wider higher up than below.
fn undercut(part: &Mesh, stock: &Stock) -> bool {
    let (lo, hi) = part.bounds();
    let mut levels = part.floors();
    levels.push(lo[2]);
    levels.sort_by(f64::total_cmp);
    let grid = grid(stock, 3.0);
    let mut below: Option<Field> = None;
    for w in levels.windows(2) {
        let middle = (w[0] + w[1]) / 2.0;
        if middle >= hi[2] {
            continue;
        }
        let here = Field::new(grid, &part.section(middle));
        if let Some(under) = &below
            && here
                .values
                .iter()
                .zip(&under.values)
                .any(|(h, u)| *h < -2.0 * grid.step && *u > 2.0 * grid.step)
        {
            return true;
        }
        below = Some(here);
    }
    false
}

/// The toolpaths of the job for the part, and what to watch out for.
pub fn toolpaths(job: &Job, part: &Mesh) -> Result<(Vec<Toolpath>, Vec<Warning>), String> {
    job.check()?;
    let (lo, hi) = part.bounds();
    if part.triangles.is_empty() || !(hi[0] - lo[0] > 0.1 && hi[2] - lo[2] > 0.1) {
        return Err("there is no part to machine".into());
    }
    if (hi[0] - lo[0]).max(hi[1] - lo[1]) > 3000.0 {
        return Err("the part is larger than 3 m".into());
    }
    let stock = job.stock(part);
    let mut warnings = Vec::new();
    if undercut(part, &stock) {
        warnings.push(Warning::Undercut);
    }
    let floors = part.floors();
    let mut out = Vec::new();
    for (index, operation) in job.operations.iter().enumerate() {
        let Some(tool) = job.tool(operation.tool()).cloned() else {
            continue;
        };
        let mut path = Path {
            moves: Vec::new(),
            safe: stock.max[2] + job.safe,
        };
        let levels = depths(stock.max[2], stock.min[2], tool.stepdown, &floors);
        let mut deepest = stock.max[2] - stock.min[2];
        match operation {
            Operation::Face { .. } => {
                deepest = stock.max[2] - hi[2];
                if deepest > 1e-6 {
                    face(&mut path, &stock, &tool, hi[2]);
                }
            }
            Operation::Contour { tabs, .. } => {
                contour(&mut path, part, &stock, &tool, *tabs, &levels);
            }
            Operation::Pocket { .. } => {
                // Below the top of the part, where there is something to
                // go around.
                let inside: Vec<f64> = levels
                    .iter()
                    .copied()
                    .filter(|z| *z < hi[2] - 1e-6)
                    .collect();
                if pocket(&mut path, part, &stock, &tool, &inside) {
                    warnings.push(Warning::Narrow { operation: index });
                }
                deepest = path
                    .moves
                    .iter()
                    .map(|m| stock.max[2] - m.to[2])
                    .fold(0.0, f64::max);
            }
            Operation::Drill { .. } => {
                drill(&mut path, part, &stock, &tool);
                deepest = 0.0;
            }
            Operation::Engrave { lines, depth, .. } => {
                if !(depth.is_finite() && *depth > 0.0 && *depth <= 20.0) {
                    return Err("engraving goes from 0 to 20 mm deep".into());
                }
                deepest = *depth;
                for line in lines.iter().filter(|l| l.len() > 1) {
                    path.rapid_to(line[0]);
                    path.plunge(line[0], hi[2] - depth);
                    for p in &line[1..] {
                        path.cut(*p, hi[2] - depth);
                    }
                }
            }
        }
        let moves = path.finish();
        if moves.is_empty() {
            warnings.push(Warning::Empty { operation: index });
            continue;
        }
        if deepest > tool.flute + 1e-6 {
            warnings.push(Warning::TooDeep { operation: index });
        }
        out.push(Toolpath {
            operation: index,
            tool,
            moves,
        });
    }
    Ok((out, warnings))
}

#[cfg(test)]
mod tests {
    use super::{MoveKind, Path, Tabs, around_with_tabs, depths, ramp, spiral};

    /// Every cutting move of the path goes down no steeper than the ramp.
    fn gentle(path: &Path, floor: f64) -> bool {
        path.moves.windows(2).all(|w| {
            let (a, b) = (w[0].to, w[1].to);
            let drop = a[2] - b[2];
            let run = (b[0] - a[0]).hypot(b[1] - a[1]);
            // Straight down only from the top of a tab into air already cut.
            w[1].kind != MoveKind::Cut || drop <= run / 15.0 + 1e-9 || run == 0.0 && a[2] <= floor
        })
    }

    #[test]
    fn a_contour_is_entered_along_a_ramp() {
        let square = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
        let mut path = Path {
            moves: Vec::new(),
            safe: 10.0,
        };
        ramp(&mut path, &square, 5.0, 3.0);
        assert!(gentle(&path, f64::MIN));
        assert_eq!(path.moves.last().map(|m| m.to[2]), Some(3.0));

        let tabs = Tabs {
            count: 4,
            over: 2.0,
            width: 8.0,
        };
        let mut path = Path {
            moves: Vec::new(),
            safe: 10.0,
        };
        around_with_tabs(&mut path, &square, 3.0, 0.0, &tabs);
        assert!(gentle(&path, 2.0));
        // Down to the bottom between the tabs, and over each of them.
        assert!(path.moves.iter().any(|m| m.to[2] == 0.0));
        let lifts = path
            .moves
            .windows(2)
            .filter(|w| w[0].to[2] < 2.0 && w[1].to[2] == 2.0)
            .count();
        assert!(lifts >= 4, "{lifts}");
    }

    #[test]
    fn a_spiral_leaves_one_ring_and_arrives_at_the_next() {
        let square = |r: f64| vec![[-r, -r], [r, -r], [r, r], [-r, r]];
        let turn = spiral(&square(1.0), &square(2.0));
        assert_eq!(turn.first(), Some(&[-1.0, -1.0]));
        let end = turn.last().copied().unwrap_or_default();
        assert!((end[0] + 2.0).abs() < 1e-9 && end[1] > 1.0, "{end:?}");
    }

    #[test]
    fn passes_stop_at_every_floor() {
        assert_eq!(depths(10.0, 0.0, 4.0, &[10.0, 5.0]), [7.5, 5.0, 2.5, 0.0]);
        assert_eq!(depths(1.0, 0.0, 5.0, &[]), [0.0]);
        assert!(depths(0.0, 0.0, 1.0, &[]).is_empty());
    }
}
