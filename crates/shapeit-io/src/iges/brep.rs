//! A solid as faces, edges and vertices with exact geometry: what STEP and
//! IGES both say in their own words.

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { scale(a, 1.0 / l) } else { a }
}

/// Some direction square to `n`.
pub fn square_to(n: V3) -> V3 {
    let other = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit(cross(other, n))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spline {
    pub degree: usize,
    /// Every knot as often as it counts.
    pub knots: Vec<f64>,
    pub points: Vec<V3>,
    pub weights: Vec<f64>,
}

impl Spline {
    pub fn line(a: V3, b: V3) -> Self {
        Spline {
            degree: 1,
            knots: vec![0.0, 0.0, 1.0, 1.0],
            points: vec![a, b],
            weights: vec![1.0, 1.0],
        }
    }

    /// An arc about `centre` from angle `from` to `to` (more than `from`),
    /// in the plane of the unit directions `x` and `y`.
    pub fn arc(centre: V3, x: V3, y: V3, radius: f64, from: f64, to: f64) -> Self {
        let sweep = to - from;
        let pieces = (sweep / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.0) as usize;
        let step = sweep / pieces as f64;
        let middle = (step / 2.0).cos();
        let at = |a: f64, r: f64| add(centre, add(scale(x, r * a.cos()), scale(y, r * a.sin())));
        let mut points = vec![at(from, radius)];
        let mut weights = vec![1.0];
        let mut knots = vec![0.0; 3];
        for i in 0..pieces {
            let a = from + step * i as f64;
            points.push(at(a + step / 2.0, radius / middle));
            points.push(at(a + step, radius));
            weights.extend([middle, 1.0]);
            let k = (i + 1) as f64 / pieces as f64;
            knots.extend([k, k]);
        }
        knots.push(1.0);
        Spline {
            degree: 2,
            knots,
            points,
            weights,
        }
    }

    pub fn reverse(&mut self) {
        self.points.reverse();
        self.weights.reverse();
        let (first, last) = (
            self.knots.first().copied().unwrap_or(0.0),
            self.knots.last().copied().unwrap_or(1.0),
        );
        self.knots.reverse();
        for k in &mut self.knots {
            *k = first + last - *k;
        }
    }

    pub fn is_line(&self) -> bool {
        self.degree == 1 && self.points.len() == 2
    }

    /// The point at `t` of the knot range, `0..=1`.
    pub fn at(&self, t: f64) -> V3 {
        let (p, n) = (self.degree, self.points.len());
        if n == 0 || self.knots.len() != n + p + 1 {
            return [0.0; 3];
        }
        let (lo, hi) = (self.knots[p], self.knots[n]);
        let u = lo + (hi - lo) * t.clamp(0.0, 1.0);
        let mut k = p;
        while k + 1 < n && self.knots[k + 1] <= u {
            k += 1;
        }
        let mut d: Vec<[f64; 4]> = (0..=p)
            .map(|j| {
                let i = j + k - p;
                let w = self.weights[i];
                let q = self.points[i];
                [q[0] * w, q[1] * w, q[2] * w, w]
            })
            .collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = j + k - p;
                let span = self.knots[i + p + 1 - r] - self.knots[i];
                let a = if span > 0.0 {
                    (u - self.knots[i]) / span
                } else {
                    0.0
                };
                d[j] = [0, 1, 2, 3].map(|c| d[j - 1][c] * (1.0 - a) + d[j][c] * a);
            }
        }
        let [x, y, z, w] = d[p];
        if w.abs() > 0.0 {
            [x / w, y / w, z / w]
        } else {
            [x, y, z]
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub u_degree: usize,
    pub v_degree: usize,
    pub u_knots: Vec<f64>,
    pub v_knots: Vec<f64>,
    /// `points[u][v]`.
    pub points: Vec<Vec<V3>>,
    pub weights: Vec<Vec<f64>>,
}

impl Patch {
    /// `profile` turned a whole turn about the axis through `origin`.
    pub fn revolve(profile: &Spline, origin: V3, axis: V3) -> Self {
        let z = unit(axis);
        let turns: Vec<Spline> = profile
            .points
            .iter()
            .map(|p| {
                let along = dot(sub(*p, origin), z);
                let centre = add(origin, scale(z, along));
                let out = sub(*p, centre);
                let radius = dot(out, out).sqrt();
                let x = if radius > 1e-12 {
                    scale(out, 1.0 / radius)
                } else {
                    square_to(z)
                };
                Spline::arc(centre, x, cross(z, x), radius, 0.0, std::f64::consts::TAU)
            })
            .collect();
        let round = Spline::arc(
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            1.0,
            0.0,
            std::f64::consts::TAU,
        );
        Patch {
            u_degree: 2,
            v_degree: profile.degree,
            u_knots: round.knots.clone(),
            v_knots: profile.knots.clone(),
            points: (0..round.points.len())
                .map(|u| turns.iter().map(|t| t.points[u]).collect())
                .collect(),
            weights: round
                .weights
                .iter()
                .map(|u| profile.weights.iter().map(|v| u * v).collect())
                .collect(),
        }
    }

    /// `profile` pushed along `by`.
    pub fn extrude(profile: &Spline, by: V3) -> Self {
        Patch {
            u_degree: profile.degree,
            v_degree: 1,
            u_knots: profile.knots.clone(),
            v_knots: vec![0.0, 0.0, 1.0, 1.0],
            points: profile
                .points
                .iter()
                .map(|p| vec![*p, add(*p, by)])
                .collect(),
            weights: profile.weights.iter().map(|w| vec![*w, *w]).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    /// A point of the plane, its normal and one direction in it.
    Plane {
        origin: V3,
        normal: V3,
        x: V3,
    },
    Patch(Patch),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    /// Runs from `from` to `to`.
    pub curve: Spline,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub surface: Surface,
    /// The face's normal is the surface's.
    pub same_sense: bool,
    /// Edges and whether each is run forwards; anticlockwise about the
    /// face's normal for the outline, clockwise for a hole. The outline is
    /// first.
    pub loops: Vec<Vec<(usize, bool)>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solid {
    pub vertices: Vec<V3>,
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
}
