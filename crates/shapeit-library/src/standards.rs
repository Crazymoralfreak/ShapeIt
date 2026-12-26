//! Tables of standard sizes. Small and built into the program: the sizes
//! come from the standards named next to each table; catalogue values (load
//! ratings of bearings) are typical and marked as such.

/// A metric coarse thread and the parts made for it.
#[derive(Clone, Copy, Debug)]
pub struct Metric {
    pub size: &'static str,
    /// Nominal diameter, mm.
    pub d: f64,
    /// Coarse pitch, mm (ISO 261, ГОСТ 8724).
    pub pitch: f64,
    /// Socket head cap screw, ISO 4762 / ГОСТ 11738: head diameter, head
    /// height, hexagon socket size, socket depth.
    pub socket: [f64; 4],
    /// Hexagon head, ISO 4017 / ISO 4032: width across flats, head height,
    /// nut height.
    pub hex_iso: [f64; 3],
    /// Hexagon head, ГОСТ 7798 / ГОСТ 5915: width across flats, head height,
    /// nut height.
    pub hex_gost: [f64; 3],
    /// Plain washer, ISO 7089 / ГОСТ 11371: inner and outer diameter,
    /// thickness.
    pub washer: [f64; 3],
    /// Heat-set insert for plastics: hole diameter, insert length.
    pub insert: [f64; 2],
}

pub const METRIC: &[Metric] = &[
    Metric {
        size: "M2",
        d: 2.0,
        pitch: 0.4,
        socket: [3.8, 2.0, 1.5, 1.0],
        hex_iso: [4.0, 1.4, 1.6],
        hex_gost: [4.0, 1.4, 1.6],
        washer: [2.2, 5.0, 0.3],
        insert: [3.2, 4.0],
    },
    Metric {
        size: "M2.5",
        d: 2.5,
        pitch: 0.45,
        socket: [4.5, 2.5, 2.0, 1.1],
        hex_iso: [5.0, 1.7, 2.0],
        hex_gost: [5.0, 1.7, 2.0],
        washer: [2.7, 6.0, 0.5],
        insert: [3.6, 5.0],
    },
    Metric {
        size: "M3",
        d: 3.0,
        pitch: 0.5,
        socket: [5.5, 3.0, 2.5, 1.3],
        hex_iso: [5.5, 2.0, 2.4],
        hex_gost: [5.5, 2.0, 2.4],
        washer: [3.2, 7.0, 0.5],
        insert: [4.0, 5.7],
    },
    Metric {
        size: "M4",
        d: 4.0,
        pitch: 0.7,
        socket: [7.0, 4.0, 3.0, 2.0],
        hex_iso: [7.0, 2.8, 3.2],
        hex_gost: [7.0, 2.8, 3.2],
        washer: [4.3, 9.0, 0.8],
        insert: [5.6, 8.1],
    },
    Metric {
        size: "M5",
        d: 5.0,
        pitch: 0.8,
        socket: [8.5, 5.0, 4.0, 2.5],
        hex_iso: [8.0, 3.5, 4.7],
        hex_gost: [8.0, 3.5, 4.0],
        washer: [5.3, 10.0, 1.0],
        insert: [6.4, 9.5],
    },
    Metric {
        size: "M6",
        d: 6.0,
        pitch: 1.0,
        socket: [10.0, 6.0, 5.0, 3.0],
        hex_iso: [10.0, 4.0, 5.2],
        hex_gost: [10.0, 4.0, 5.0],
        washer: [6.4, 12.0, 1.6],
        insert: [8.0, 12.7],
    },
    Metric {
        size: "M8",
        d: 8.0,
        pitch: 1.25,
        socket: [13.0, 8.0, 6.0, 4.0],
        hex_iso: [13.0, 5.3, 6.8],
        hex_gost: [13.0, 5.5, 6.5],
        washer: [8.4, 16.0, 1.6],
        insert: [9.7, 12.7],
    },
    Metric {
        size: "M10",
        d: 10.0,
        pitch: 1.5,
        socket: [16.0, 10.0, 8.0, 5.0],
        hex_iso: [16.0, 6.4, 8.4],
        hex_gost: [17.0, 7.0, 8.0],
        washer: [10.5, 20.0, 2.0],
        insert: [12.0, 12.7],
    },
    Metric {
        size: "M12",
        d: 12.0,
        pitch: 1.75,
        socket: [18.0, 12.0, 10.0, 6.0],
        hex_iso: [18.0, 7.5, 10.8],
        hex_gost: [19.0, 8.0, 10.0],
        washer: [13.0, 24.0, 2.5],
        insert: [14.0, 15.0],
    },
    Metric {
        size: "M16",
        d: 16.0,
        pitch: 2.0,
        socket: [24.0, 16.0, 14.0, 8.0],
        hex_iso: [24.0, 10.0, 14.8],
        hex_gost: [24.0, 10.0, 13.0],
        washer: [17.0, 30.0, 3.0],
        insert: [18.0, 20.0],
    },
    Metric {
        size: "M20",
        d: 20.0,
        pitch: 2.5,
        socket: [30.0, 20.0, 17.0, 10.0],
        hex_iso: [30.0, 12.5, 18.0],
        hex_gost: [30.0, 13.0, 16.0],
        washer: [21.0, 37.0, 3.0],
        insert: [22.0, 25.0],
    },
    Metric {
        size: "M24",
        d: 24.0,
        pitch: 3.0,
        socket: [36.0, 24.0, 19.0, 12.0],
        hex_iso: [36.0, 15.0, 21.5],
        hex_gost: [36.0, 15.0, 19.0],
        washer: [25.0, 44.0, 4.0],
        insert: [26.0, 30.0],
    },
];

pub const METRIC_SIZES: &[&str] = &[
    "M2", "M2.5", "M3", "M4", "M5", "M6", "M8", "M10", "M12", "M16", "M20", "M24",
];

/// Coarse metric threads, ISO 261: name, diameter and pitch. More sizes
/// than there is hardware for: a hole is tapped to any of these.
pub const THREADS: &[(&str, f64, f64)] = &[
    ("M2", 2.0, 0.4),
    ("M2.5", 2.5, 0.45),
    ("M3", 3.0, 0.5),
    ("M4", 4.0, 0.7),
    ("M5", 5.0, 0.8),
    ("M6", 6.0, 1.0),
    ("M8", 8.0, 1.25),
    ("M10", 10.0, 1.5),
    ("M12", 12.0, 1.75),
    ("M14", 14.0, 2.0),
    ("M16", 16.0, 2.0),
    ("M18", 18.0, 2.5),
    ("M20", 20.0, 2.5),
    ("M22", 22.0, 2.5),
    ("M24", 24.0, 3.0),
];

pub fn metric(size: &str) -> Option<&'static Metric> {
    METRIC.iter().find(|m| m.size == size)
}

impl Metric {
    /// Tensile stress area, mm² (ISO 898-1): π/4 · (d − 0.9382·P)².
    pub fn stress_area(&self) -> f64 {
        let d = self.d - 0.9382 * self.pitch;
        std::f64::consts::FRAC_PI_4 * d * d
    }
}

/// Strength of a bolt's property class, ISO 898-1 / ГОСТ ISO 898-1:
/// tensile strength and yield, MPa.
pub fn property_class(name: &str) -> Option<[f64; 2]> {
    Some(match name {
        "4.6" => [400.0, 240.0],
        "5.8" => [500.0, 400.0],
        "8.8" => [800.0, 640.0],
        "10.9" => [1000.0, 900.0],
        "12.9" => [1200.0, 1080.0],
        "A2-70" => [700.0, 450.0],
        _ => return None,
    })
}

pub const PROPERTY_CLASSES: &[&str] = &["4.6", "5.8", "8.8", "10.9", "12.9", "A2-70"];

/// A deep groove ball bearing, ISO 15: bore, outside diameter, width (mm),
/// and its basic dynamic and static load ratings (kN) — typical catalogue
/// values; the maker's catalogue is the reference.
#[derive(Clone, Copy, Debug)]
pub struct Bearing {
    pub name: &'static str,
    pub d: f64,
    pub outer: f64,
    pub width: f64,
    pub dynamic: f64,
    pub static_rating: f64,
}

const fn bearing(
    name: &'static str,
    d: f64,
    outer: f64,
    width: f64,
    dynamic: f64,
    static_rating: f64,
) -> Bearing {
    Bearing {
        name,
        d,
        outer,
        width,
        dynamic,
        static_rating,
    }
}

pub const BEARINGS: &[Bearing] = &[
    bearing("623", 3.0, 10.0, 4.0, 0.63, 0.25),
    bearing("625", 5.0, 16.0, 5.0, 1.14, 0.38),
    bearing("626", 6.0, 19.0, 6.0, 2.34, 0.95),
    bearing("688", 8.0, 16.0, 5.0, 1.33, 0.57),
    bearing("608", 8.0, 22.0, 7.0, 3.45, 1.37),
    bearing("6000", 10.0, 26.0, 8.0, 4.75, 1.96),
    bearing("6001", 12.0, 28.0, 8.0, 5.4, 2.36),
    bearing("6002", 15.0, 32.0, 9.0, 5.85, 2.85),
    bearing("6003", 17.0, 35.0, 10.0, 6.37, 3.25),
    bearing("6004", 20.0, 42.0, 12.0, 9.95, 5.0),
    bearing("6005", 25.0, 47.0, 12.0, 11.9, 6.55),
    bearing("6200", 10.0, 30.0, 9.0, 5.4, 2.36),
    bearing("6201", 12.0, 32.0, 10.0, 7.28, 3.1),
    bearing("6202", 15.0, 35.0, 11.0, 8.06, 3.75),
    bearing("6203", 17.0, 40.0, 12.0, 9.95, 4.75),
    bearing("6204", 20.0, 47.0, 14.0, 13.5, 6.55),
    bearing("6205", 25.0, 52.0, 15.0, 14.8, 7.8),
    bearing("6206", 30.0, 62.0, 16.0, 20.3, 11.2),
];

pub const BEARING_NAMES: &[&str] = &[
    "623", "625", "626", "688", "608", "6000", "6001", "6002", "6003", "6004", "6005", "6200",
    "6201", "6202", "6203", "6204", "6205", "6206",
];

pub fn bearing_named(name: &str) -> Option<&'static Bearing> {
    BEARINGS.iter().find(|b| b.name == name)
}

/// A roller chain, ISO 606 / ГОСТ 13568: pitch, roller diameter, inner
/// width (mm).
#[derive(Clone, Copy, Debug)]
pub struct Chain {
    pub name: &'static str,
    pub pitch: f64,
    pub roller: f64,
    pub width: f64,
}

pub const CHAINS: &[Chain] = &[
    Chain {
        name: "05B",
        pitch: 8.0,
        roller: 5.0,
        width: 3.0,
    },
    Chain {
        name: "06B",
        pitch: 9.525,
        roller: 6.35,
        width: 5.72,
    },
    Chain {
        name: "08A",
        pitch: 12.7,
        roller: 7.92,
        width: 7.85,
    },
    Chain {
        name: "08B",
        pitch: 12.7,
        roller: 8.51,
        width: 7.75,
    },
    Chain {
        name: "10A",
        pitch: 15.875,
        roller: 10.16,
        width: 9.4,
    },
    Chain {
        name: "10B",
        pitch: 15.875,
        roller: 10.16,
        width: 9.65,
    },
    Chain {
        name: "12A",
        pitch: 19.05,
        roller: 11.91,
        width: 12.57,
    },
    Chain {
        name: "12B",
        pitch: 19.05,
        roller: 12.07,
        width: 11.68,
    },
];

pub const CHAIN_NAMES: &[&str] = &["05B", "06B", "08A", "08B", "10A", "10B", "12A", "12B"];

pub fn chain(name: &str) -> Option<&'static Chain> {
    CHAINS.iter().find(|c| c.name == name)
}

/// The groove of a toothed belt's pulley.
#[derive(Clone, Copy, Debug)]
pub enum Groove {
    /// A round groove of this radius.
    Round { radius: f64 },
    /// A trapezoid: width at the top and at the bottom.
    Trapezoid { top: f64, bottom: f64 },
}

/// A synchronous belt: pitch, groove depth, the groove, and the pitch line
/// offset (the belt's pitch line lies outside the pulley by it), mm. The
/// groove shapes are simplified; they mesh with the belt but are not the
/// makers' exact curves.
#[derive(Clone, Copy, Debug)]
pub struct Belt {
    pub name: &'static str,
    pub pitch: f64,
    pub depth: f64,
    pub groove: Groove,
    pub offset: f64,
}

pub const BELTS: &[Belt] = &[
    Belt {
        name: "GT2",
        pitch: 2.0,
        depth: 0.75,
        groove: Groove::Round { radius: 0.555 },
        offset: 0.254,
    },
    Belt {
        name: "GT3",
        pitch: 3.0,
        depth: 1.14,
        groove: Groove::Round { radius: 0.85 },
        offset: 0.381,
    },
    Belt {
        name: "HTD3M",
        pitch: 3.0,
        depth: 1.17,
        groove: Groove::Round { radius: 0.86 },
        offset: 0.381,
    },
    Belt {
        name: "HTD5M",
        pitch: 5.0,
        depth: 2.06,
        groove: Groove::Round { radius: 1.49 },
        offset: 0.5715,
    },
    Belt {
        name: "T5",
        pitch: 5.0,
        depth: 1.25,
        groove: Groove::Trapezoid {
            top: 2.7,
            bottom: 1.8,
        },
        offset: 0.3,
    },
];

pub const BELT_NAMES: &[&str] = &["GT2", "GT3", "HTD3M", "HTD5M", "T5"];

pub fn belt(name: &str) -> Option<&'static Belt> {
    BELTS.iter().find(|b| b.name == name)
}

/// A parallel key, ISO/R 773 / ГОСТ 23360, for shafts over `over` and up
/// to `to` mm: width, height, depth of the shaft's groove.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub over: f64,
    pub to: f64,
    pub width: f64,
    pub height: f64,
    pub shaft_depth: f64,
}

const fn key(over: f64, to: f64, width: f64, height: f64, shaft_depth: f64) -> Key {
    Key {
        over,
        to,
        width,
        height,
        shaft_depth,
    }
}

pub const KEYS: &[Key] = &[
    key(6.0, 8.0, 2.0, 2.0, 1.2),
    key(8.0, 10.0, 3.0, 3.0, 1.8),
    key(10.0, 12.0, 4.0, 4.0, 2.5),
    key(12.0, 17.0, 5.0, 5.0, 3.0),
    key(17.0, 22.0, 6.0, 6.0, 3.5),
    key(22.0, 30.0, 8.0, 7.0, 4.0),
    key(30.0, 38.0, 10.0, 8.0, 5.0),
    key(38.0, 44.0, 12.0, 8.0, 5.0),
    key(44.0, 50.0, 14.0, 9.0, 5.5),
    key(50.0, 58.0, 16.0, 10.0, 6.0),
    key(58.0, 65.0, 18.0, 11.0, 7.0),
    key(65.0, 75.0, 20.0, 12.0, 7.5),
];

/// The key for a shaft of diameter `d`.
pub fn key_for(d: f64) -> Option<&'static Key> {
    KEYS.iter().find(|k| d > k.over && d <= k.to)
}

/// Pitches of knurling, ГОСТ 21474 / DIN 82, mm.
pub const KNURL_PITCHES: &[&str] = &["0.5", "0.6", "0.8", "1.0", "1.2", "1.6"];

/// A material for the calculations: yield and tensile strength (MPa),
/// Young's and shear moduli (GPa), Poisson's ratio, density (g/cm³), the
/// allowed bearing pressure of a joint (MPa) and allowed strain of a snap
/// fit (fraction).
#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub name: &'static str,
    pub yield_strength: f64,
    pub tensile: f64,
    pub young: f64,
    pub shear: f64,
    pub poisson: f64,
    pub density: f64,
    pub bearing_pressure: f64,
    pub strain: f64,
    /// Allowed contact and bending stress of gear teeth, MPa.
    pub gear: [f64; 2],
}

#[allow(clippy::too_many_arguments)]
const fn material(
    name: &'static str,
    yield_strength: f64,
    tensile: f64,
    young: f64,
    poisson: f64,
    density: f64,
    bearing_pressure: f64,
    strain: f64,
    gear: [f64; 2],
) -> Material {
    Material {
        name,
        yield_strength,
        tensile,
        young,
        shear: young / (2.0 * (1.0 + poisson)),
        poisson,
        density,
        bearing_pressure,
        strain,
        gear,
    }
}

pub const MATERIALS: &[Material] = &[
    // Steel 45 (C45), normalised; ГОСТ 1050.
    material(
        "steel_45",
        355.0,
        600.0,
        210.0,
        0.3,
        7.85,
        120.0,
        0.0,
        [470.0, 360.0],
    ),
    // Steel 40Х (41Cr4), hardened and tempered; ГОСТ 4543.
    material(
        "steel_40x",
        785.0,
        980.0,
        210.0,
        0.3,
        7.85,
        150.0,
        0.0,
        [610.0, 486.0],
    ),
    // Structural steel Ст3 (S235).
    material(
        "steel_st3",
        235.0,
        370.0,
        210.0,
        0.3,
        7.85,
        100.0,
        0.0,
        [400.0, 300.0],
    ),
    // Stainless 12Х18Н10Т (AISI 321).
    material(
        "stainless",
        205.0,
        520.0,
        198.0,
        0.3,
        7.9,
        90.0,
        0.0,
        [380.0, 280.0],
    ),
    // Aluminium Д16Т (2024-T4).
    material(
        "aluminium",
        290.0,
        440.0,
        72.0,
        0.33,
        2.78,
        60.0,
        0.0,
        [250.0, 150.0],
    ),
    // Brass ЛС59-1.
    material(
        "brass",
        200.0,
        400.0,
        100.0,
        0.35,
        8.5,
        60.0,
        0.0,
        [300.0, 150.0],
    ),
    // Polyamide 6 (dry).
    material("pa6", 70.0, 80.0, 2.8, 0.39, 1.14, 20.0, 0.04, [60.0, 40.0]),
    // Polyoxymethylene (POM-C).
    material("pom", 65.0, 67.0, 2.8, 0.37, 1.41, 20.0, 0.03, [60.0, 45.0]),
    // ABS.
    material(
        "abs",
        40.0,
        43.0,
        2.3,
        0.35,
        1.05,
        15.0,
        0.025,
        [35.0, 25.0],
    ),
    // PLA, printed.
    material("pla", 50.0, 55.0, 3.5, 0.36, 1.24, 15.0, 0.02, [40.0, 30.0]),
    // PETG, printed.
    material(
        "petg",
        45.0,
        50.0,
        2.1,
        0.38,
        1.27,
        15.0,
        0.035,
        [35.0, 25.0],
    ),
];

pub const MATERIAL_NAMES: &[&str] = &[
    "steel_45",
    "steel_40x",
    "steel_st3",
    "stainless",
    "aluminium",
    "brass",
    "pa6",
    "pom",
    "abs",
    "pla",
    "petg",
];

pub fn material_named(name: &str) -> Option<&'static Material> {
    MATERIALS.iter().find(|m| m.name == name)
}

/// Lewis form factor of a 20° full-depth tooth by number of teeth.
pub fn lewis_factor(teeth: u32) -> f64 {
    const TABLE: &[(f64, f64)] = &[
        (12.0, 0.245),
        (15.0, 0.290),
        (17.0, 0.303),
        (20.0, 0.320),
        (24.0, 0.337),
        (30.0, 0.359),
        (40.0, 0.389),
        (50.0, 0.408),
        (60.0, 0.421),
        (80.0, 0.435),
        (100.0, 0.446),
        (150.0, 0.459),
        (300.0, 0.471),
    ];
    let z = f64::from(teeth);
    if z <= TABLE[0].0 {
        return TABLE[0].1;
    }
    for w in TABLE.windows(2) {
        let ((z0, y0), (z1, y1)) = (w[0], w[1]);
        if z <= z1 {
            return y0 + (y1 - y0) * (z - z0) / (z1 - z0);
        }
    }
    TABLE[TABLE.len() - 1].1
}

/// Cross-sections of bars: aluminium T-slot profiles and steel sections.
pub const SECTIONS: &[&str] = &[
    "al_2020",
    "al_3030",
    "al_4040",
    "al_4080",
    "angle_20x3",
    "angle_25x3",
    "angle_32x4",
    "angle_40x4",
    "angle_50x5",
    "angle_63x5",
    "tube_sq_20x2",
    "tube_sq_25x2",
    "tube_sq_40x2",
    "tube_sq_40x3",
    "tube_sq_50x3",
    "tube_sq_60x3",
    "tube_rd_21.3x2.8",
    "tube_rd_26.8x2.8",
    "tube_rd_33.5x3.2",
    "tube_rd_42.3x3.2",
    "flat_20x4",
    "flat_40x4",
    "flat_50x5",
];
