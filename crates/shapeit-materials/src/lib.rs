//! The material library (plan, phase 9): how a body looks, what it weighs
//! and what it costs.
//!
//! The built-in materials ship with the program and need no files: their
//! textures are drawn by the shader from the material's numbers (brushed
//! metal, wood, stone grain, print layers, carbon weave), so the library is
//! free of image licences and takes no room in the installer. A person adds
//! materials of their own from a `.shapeit-material` file; a document keeps
//! copies of the ones it uses, so it opens the same on another computer.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// The pattern the shader draws over a material's colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Texture {
    #[default]
    Plain,
    /// Fine streaks one way, as on brushed metal.
    Brushed,
    /// Growth rings and grain of wood.
    #[serde(rename = "wood")]
    Rings,
    /// Speckles of stone, concrete or cast metal.
    Grain,
    /// The layer lines of a 3D print.
    Layers,
    /// A twill weave of carbon fibre.
    Carbon,
}

impl Texture {
    pub const ALL: [Texture; 6] = [
        Texture::Plain,
        Texture::Brushed,
        Texture::Rings,
        Texture::Grain,
        Texture::Layers,
        Texture::Carbon,
    ];

    /// The number the shader reads.
    pub fn code(self) -> f32 {
        match self {
            Texture::Plain => 0.0,
            Texture::Brushed => 1.0,
            Texture::Rings => 2.0,
            Texture::Grain => 3.0,
            Texture::Layers => 4.0,
            Texture::Carbon => 5.0,
        }
    }
}

/// How a material looks: a physically based description the renderer
/// draws with any environment.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// sRGB colour.
    pub colour: [u8; 3],
    /// 0: a dielectric (plastic, wood, glass), 1: a metal.
    pub metallic: f32,
    /// 0: a mirror, 1: fully matte.
    pub roughness: f32,
    /// 1: opaque; below 1 the body is seen through (glass).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "is_plain")]
    pub texture: Texture,
    /// The size of the texture's pattern, millimetres: a ring of wood, a
    /// print layer, a weave.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f32,
}

fn one() -> f32 {
    1.0
}

fn is_one(v: &f32) -> bool {
    *v == 1.0
}

fn is_plain(t: &Texture) -> bool {
    *t == Texture::Plain
}

impl Default for Look {
    fn default() -> Self {
        Look {
            colour: [180, 184, 190],
            metallic: 0.0,
            roughness: 0.5,
            opacity: 1.0,
            texture: Texture::Plain,
            scale: 1.0,
        }
    }
}

impl Look {
    /// The colour in linear light, as the renderer mixes it.
    pub fn linear(&self) -> [f32; 3] {
        self.colour.map(|c| {
            let v = f32::from(c) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    /// What the shader reads besides the colour: metallic, roughness,
    /// texture and its scale.
    pub fn shader(&self) -> [f32; 4] {
        [
            self.metallic.clamp(0.0, 1.0),
            self.roughness.clamp(0.02, 1.0),
            self.texture.code(),
            self.scale.max(0.01),
        ]
    }
}

/// The kind of a material, for grouping in the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Metal,
    Plastic,
    Wood,
    Glass,
    Stone,
    Rubber,
    Other,
}

impl Group {
    pub const ALL: [Group; 7] = [
        Group::Metal,
        Group::Plastic,
        Group::Wood,
        Group::Glass,
        Group::Stone,
        Group::Rubber,
        Group::Other,
    ];
}

/// A material: its look, its density and, if known, its price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// Built-in materials have a fixed id ("aluminium"); a person's own
    /// start with "user:".
    pub id: String,
    /// The name a person gave; built-in materials are named in the
    /// interface language instead and leave it empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub group: Group,
    pub look: Look,
    /// g/cm³.
    pub density: f64,
    /// Price of a kilogram, in the person's currency; 0: unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub price: f64,
    /// The material of the engineering calculations it stands for, if any
    /// ("steel_45", "pla").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub engineering: String,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Material {
    pub fn is_builtin(&self) -> bool {
        !self.id.starts_with(USER)
    }

    /// The mass of `volume` mm³ of it, grams.
    pub fn mass(&self, volume: f64) -> f64 {
        volume.abs() / 1000.0 * self.density
    }

    /// What `volume` mm³ of it costs, or `None` when the price is unknown.
    pub fn cost(&self, volume: f64) -> Option<f64> {
        (self.price > 0.0).then(|| self.mass(volume) / 1000.0 * self.price)
    }

    /// Whether the numbers make sense; the message says what is wrong.
    pub fn check(&self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("a material needs an id".into());
        }
        let l = &self.look;
        let unit = |v: f32| (0.0..=1.0).contains(&v);
        if !unit(l.metallic) || !unit(l.roughness) || !unit(l.opacity) {
            return Err(format!(
                "{}: metallic, roughness and opacity go from 0 to 1",
                self.id
            ));
        }
        if !(0.01..=100.0).contains(&l.scale) {
            return Err(format!(
                "{}: the texture scale goes from 0.01 to 100 mm",
                self.id
            ));
        }
        if !(0.01..=30.0).contains(&self.density) {
            return Err(format!(
                "{}: the density goes from 0.01 to 30 g/cm³",
                self.id
            ));
        }
        if !(0.0..=1e7).contains(&self.price) {
            return Err(format!("{}: the price cannot be negative", self.id));
        }
        Ok(())
    }
}

/// The prefix of a person's own material ids.
pub const USER: &str = "user:";

/// The material of a body without one.
pub const DEFAULT: &str = "default";

#[allow(clippy::too_many_arguments)]
fn builtin(
    id: &str,
    group: Group,
    colour: [u8; 3],
    metallic: f32,
    roughness: f32,
    texture: Texture,
    scale: f32,
    density: f64,
    price: f64,
    engineering: &str,
) -> Material {
    Material {
        id: id.into(),
        name: String::new(),
        group,
        look: Look {
            colour,
            metallic,
            roughness,
            opacity: 1.0,
            texture,
            scale,
        },
        density,
        price,
        engineering: engineering.into(),
    }
}

/// The materials that ship with ShapeIt. Prices are typical retail ones in
/// roubles per kilogram; a person sets their own in the material card.
pub fn library() -> &'static [Material] {
    static LIBRARY: OnceLock<Vec<Material>> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        use Group::*;
        use Texture::*;
        let mut glass = builtin(
            "glass",
            Glass,
            [222, 236, 240],
            0.0,
            0.03,
            Plain,
            1.0,
            2.5,
            300.0,
            "",
        );
        glass.look.opacity = 0.25;
        let mut frosted = builtin(
            "glass_frosted",
            Glass,
            [232, 240, 244],
            0.0,
            0.45,
            Plain,
            1.0,
            2.5,
            400.0,
            "",
        );
        frosted.look.opacity = 0.55;
        let mut acrylic = builtin(
            "acrylic",
            Plastic,
            [236, 244, 248],
            0.0,
            0.05,
            Plain,
            1.0,
            1.18,
            900.0,
            "",
        );
        acrylic.look.opacity = 0.35;
        vec![
            builtin(
                DEFAULT,
                Other,
                [180, 184, 190],
                0.0,
                0.5,
                Plain,
                1.0,
                1.0,
                0.0,
                "",
            ),
            // Metals.
            builtin(
                "steel",
                Metal,
                [160, 163, 166],
                1.0,
                0.38,
                Grain,
                4.0,
                7.85,
                90.0,
                "steel_st3",
            ),
            builtin(
                "steel_45",
                Metal,
                [150, 152, 156],
                1.0,
                0.32,
                Grain,
                4.0,
                7.85,
                120.0,
                "steel_45",
            ),
            builtin(
                "stainless",
                Metal,
                [198, 200, 202],
                1.0,
                0.22,
                Brushed,
                1.0,
                7.9,
                450.0,
                "stainless",
            ),
            builtin(
                "aluminium",
                Metal,
                [210, 212, 216],
                1.0,
                0.30,
                Brushed,
                1.0,
                2.7,
                350.0,
                "aluminium",
            ),
            builtin(
                "aluminium_black",
                Metal,
                [40, 42, 46],
                0.9,
                0.42,
                Plain,
                1.0,
                2.7,
                420.0,
                "aluminium",
            ),
            builtin(
                "aluminium_blue",
                Metal,
                [52, 96, 170],
                0.9,
                0.40,
                Plain,
                1.0,
                2.7,
                420.0,
                "aluminium",
            ),
            builtin(
                "aluminium_red",
                Metal,
                [168, 40, 44],
                0.9,
                0.40,
                Plain,
                1.0,
                2.7,
                420.0,
                "aluminium",
            ),
            builtin(
                "brass",
                Metal,
                [222, 186, 110],
                1.0,
                0.25,
                Plain,
                1.0,
                8.5,
                900.0,
                "brass",
            ),
            builtin(
                "copper",
                Metal,
                [236, 150, 112],
                1.0,
                0.25,
                Plain,
                1.0,
                8.96,
                1100.0,
                "",
            ),
            builtin(
                "titanium",
                Metal,
                [176, 172, 166],
                1.0,
                0.35,
                Brushed,
                1.0,
                4.5,
                3500.0,
                "",
            ),
            builtin(
                "cast_iron",
                Metal,
                [96, 96, 98],
                1.0,
                0.70,
                Grain,
                3.0,
                7.2,
                80.0,
                "",
            ),
            builtin(
                "gold",
                Metal,
                [255, 206, 92],
                1.0,
                0.15,
                Plain,
                1.0,
                19.3,
                0.0,
                "",
            ),
            builtin(
                "chrome",
                Metal,
                [232, 234, 238],
                1.0,
                0.06,
                Plain,
                1.0,
                7.19,
                0.0,
                "",
            ),
            // Plastics for printing: the layer texture is 0.2 mm.
            builtin(
                "pla_white",
                Plastic,
                [236, 236, 232],
                0.0,
                0.45,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "pla_black",
                Plastic,
                [30, 30, 32],
                0.0,
                0.40,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "pla_grey",
                Plastic,
                [128, 130, 134],
                0.0,
                0.45,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "pla_red",
                Plastic,
                [200, 36, 40],
                0.0,
                0.42,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "pla_orange",
                Plastic,
                [240, 118, 24],
                0.0,
                0.42,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "pla_yellow",
                Plastic,
                [244, 204, 32],
                0.0,
                0.42,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "pla_green",
                Plastic,
                [40, 150, 72],
                0.0,
                0.42,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "pla_blue",
                Plastic,
                [30, 90, 200],
                0.0,
                0.42,
                Layers,
                0.2,
                1.24,
                1800.0,
                "pla",
            ),
            builtin(
                "petg",
                Plastic,
                [70, 120, 160],
                0.0,
                0.22,
                Layers,
                0.2,
                1.27,
                1900.0,
                "petg",
            ),
            builtin(
                "abs",
                Plastic,
                [220, 220, 214],
                0.0,
                0.50,
                Layers,
                0.2,
                1.04,
                1700.0,
                "abs",
            ),
            builtin(
                "tpu",
                Rubber,
                [50, 52, 56],
                0.0,
                0.75,
                Layers,
                0.2,
                1.21,
                3000.0,
                "",
            ),
            builtin(
                "nylon",
                Plastic,
                [232, 228, 214],
                0.0,
                0.60,
                Plain,
                1.0,
                1.14,
                2500.0,
                "pa6",
            ),
            builtin(
                "pom",
                Plastic,
                [244, 244, 240],
                0.0,
                0.35,
                Plain,
                1.0,
                1.41,
                600.0,
                "pom",
            ),
            builtin(
                "resin_grey",
                Plastic,
                [150, 152, 156],
                0.0,
                0.30,
                Plain,
                1.0,
                1.12,
                3500.0,
                "",
            ),
            acrylic,
            builtin(
                "carbon",
                Plastic,
                [36, 38, 42],
                0.0,
                0.30,
                Carbon,
                4.0,
                1.55,
                6000.0,
                "",
            ),
            // Wood: the ring scale is the spacing of growth rings.
            builtin(
                "oak",
                Wood,
                [176, 130, 84],
                0.0,
                0.65,
                Rings,
                4.0,
                0.75,
                150.0,
                "",
            ),
            builtin(
                "walnut",
                Wood,
                [104, 70, 46],
                0.0,
                0.60,
                Rings,
                3.0,
                0.65,
                300.0,
                "",
            ),
            builtin(
                "birch_plywood",
                Wood,
                [222, 196, 152],
                0.0,
                0.70,
                Rings,
                6.0,
                0.68,
                120.0,
                "",
            ),
            builtin(
                "pine",
                Wood,
                [226, 190, 130],
                0.0,
                0.70,
                Rings,
                5.0,
                0.52,
                60.0,
                "",
            ),
            builtin(
                "mdf",
                Wood,
                [170, 138, 100],
                0.0,
                0.80,
                Grain,
                1.0,
                0.75,
                50.0,
                "",
            ),
            // Glass.
            glass,
            frosted,
            // Stone.
            builtin(
                "concrete",
                Stone,
                [160, 158, 152],
                0.0,
                0.90,
                Grain,
                2.0,
                2.4,
                10.0,
                "",
            ),
            builtin(
                "granite",
                Stone,
                [120, 116, 112],
                0.0,
                0.35,
                Grain,
                1.5,
                2.7,
                60.0,
                "",
            ),
            builtin(
                "ceramic",
                Stone,
                [244, 244, 240],
                0.0,
                0.12,
                Plain,
                1.0,
                2.4,
                0.0,
                "",
            ),
            // Rubber.
            builtin(
                "rubber",
                Rubber,
                [36, 36, 38],
                0.0,
                0.90,
                Plain,
                1.0,
                1.2,
                400.0,
                "",
            ),
            builtin(
                "silicone",
                Rubber,
                [210, 70, 60],
                0.0,
                0.55,
                Plain,
                1.0,
                1.1,
                2000.0,
                "",
            ),
        ]
    })
}

/// The material `id`: one of the document's own `custom` ones or one of the
/// library.
pub fn find<'a>(id: &str, custom: &'a [Material]) -> Option<&'a Material>
where
    'static: 'a,
{
    custom
        .iter()
        .find(|m| m.id == id)
        .or_else(|| library().iter().find(|m| m.id == id))
}

/// The material `id`, or the default one when there is no such material.
pub fn resolve<'a>(id: &str, custom: &'a [Material]) -> &'a Material
where
    'static: 'a,
{
    find(id, custom)
        .or_else(|| find(DEFAULT, &[]))
        .unwrap_or_else(|| &library()[0])
}

/// Materials read from a `.shapeit-material` file: one material or a list.
/// Their ids get the "user:" prefix, so a person's material never stands in
/// for a built-in one.
pub fn read(text: &str) -> Result<Vec<Material>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("not a material file: {e}"))?;
    let list = match value {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(_) => vec![value],
        _ => return Err("a material file holds a material or a list of them".into()),
    };
    if list.is_empty() {
        return Err("the file has no materials".into());
    }
    if list.len() > 1000 {
        return Err("a material file holds at most 1000 materials".into());
    }
    let mut out = Vec::new();
    for item in list {
        let mut material: Material =
            serde_json::from_value(item).map_err(|e| format!("not a material: {e}"))?;
        if !material.id.starts_with(USER) {
            material.id = format!("{USER}{}", material.id);
        }
        if material.name.is_empty() {
            material.name = material.id[USER.len()..].to_string();
        }
        material.check()?;
        out.push(material);
    }
    Ok(out)
}

/// `materials` as a `.shapeit-material` file.
pub fn write(materials: &[Material]) -> String {
    serde_json::to_string_pretty(materials).unwrap_or_default()
}

/// A lighting environment of the realistic view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Environment {
    /// Softboxes over a grey floor: even light that shows form.
    Studio,
    /// A blue sky with the sun and the ground.
    Outdoor,
    /// A room with windows down one side and warm lamps.
    Workshop,
    /// A dark room with two bright strip lights: strong reflections.
    Showroom,
}

impl Environment {
    pub const ALL: [Environment; 4] = [
        Environment::Studio,
        Environment::Outdoor,
        Environment::Workshop,
        Environment::Showroom,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Environment::Studio => "studio",
            Environment::Outdoor => "outdoor",
            Environment::Workshop => "workshop",
            Environment::Showroom => "showroom",
        }
    }

    pub fn from_id(id: &str) -> Option<Environment> {
        Environment::ALL.into_iter().find(|e| e.id() == id)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_sound() {
        let lib = library();
        assert!(lib.len() >= 30);
        let mut ids = std::collections::BTreeSet::new();
        for m in lib {
            m.check().unwrap();
            assert!(ids.insert(m.id.clone()), "{} twice", m.id);
            assert!(m.is_builtin());
        }
        for g in Group::ALL {
            if g != Group::Other {
                assert!(lib.iter().any(|m| m.group == g), "{g:?} empty");
            }
        }
        assert_eq!(lib[0].id, DEFAULT);
    }

    #[test]
    fn mass_and_cost() {
        let al = find("aluminium", &[]).unwrap();
        // 10 cm³ of aluminium is 27 g.
        assert!((al.mass(10_000.0) - 27.0).abs() < 1e-9);
        let cost = al.cost(1_000_000.0).unwrap();
        assert!((cost - 2.7 * 350.0).abs() < 1e-6);
        assert!(find("gold", &[]).unwrap().cost(1.0).is_none());
    }

    #[test]
    fn a_persons_material_comes_from_a_file() {
        let text = r#"{"id":"walnut_oiled","name":"Орех с маслом","group":"wood",
            "look":{"colour":[90,60,40],"metallic":0,"roughness":0.3,"texture":"wood","scale":3},
            "density":0.66,"price":350}"#;
        let list = read(text).unwrap();
        assert_eq!(list[0].id, "user:walnut_oiled");
        assert!(!list[0].is_builtin());
        let back = read(&write(&list)).unwrap();
        assert_eq!(back, list);
        assert_eq!(
            find("user:walnut_oiled", &list).unwrap().name,
            "Орех с маслом"
        );
        assert_eq!(resolve("nothing", &list).id, DEFAULT);
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(read("3").is_err());
        assert!(read("[]").is_err());
        let bad = r#"{"id":"x","group":"metal","look":{"colour":[1,2,3],"metallic":2,"roughness":0.3},"density":1}"#;
        assert!(read(bad).unwrap_err().contains("metallic"));
        let heavy = r#"{"id":"x","group":"metal","look":{"colour":[1,2,3],"metallic":1,"roughness":0.3},"density":300}"#;
        assert!(read(heavy).unwrap_err().contains("density"));
    }

    #[test]
    fn looks_go_to_the_shader() {
        let m = find("pla_red", &[]).unwrap();
        let s = m.look.shader();
        assert_eq!(s[2], Texture::Layers.code());
        assert!((s[3] - 0.2).abs() < 1e-6);
        let lin = m.look.linear();
        assert!(lin[0] > lin[1] && lin[0] < 1.0);
        assert_eq!(Environment::from_id("outdoor"), Some(Environment::Outdoor));
    }
}
