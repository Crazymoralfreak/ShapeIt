//! What a print takes (Д-6): the material in walls and infill, its mass and
//! price, and the time of extruding it. An estimate: the slicer knows the
//! exact time.

use serde::{Deserialize, Serialize};

use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// g/cm³.
    pub density: f64,
    /// Price of a kilogram.
    pub price: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// mm.
    pub layer_height: f64,
    /// mm; walls, top and bottom.
    pub wall: f64,
    /// 0..1.
    pub infill: f64,
    /// mm³/s the hotend lays down.
    pub flow: f64,
    /// Seconds lost on each layer (travel, retraction).
    pub layer_overhead: f64,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: "0.2".into(),
            layer_height: 0.2,
            wall: 1.2,
            infill: 0.2,
            flow: 8.0,
            layer_overhead: 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Estimate {
    /// mm³ of plastic.
    pub volume: f64,
    /// Grams.
    pub mass: f64,
    pub cost: f64,
    /// Seconds.
    pub time: f64,
}

/// A part of `volume` mm³ and `area` mm² of surface, `height` mm tall.
pub fn estimate(
    volume: f64,
    area: f64,
    height: f64,
    profile: &Profile,
    material: Material,
) -> Result<Estimate, Error> {
    let positive = [
        volume,
        area,
        height,
        profile.layer_height,
        profile.flow,
        material.density,
    ];
    let rest = [profile.wall, profile.layer_overhead, material.price];
    if positive.iter().any(|v| !v.is_finite() || *v <= 0.0)
        || rest.iter().any(|v| !v.is_finite() || *v < 0.0)
        || !(0.0..=1.0).contains(&profile.infill)
    {
        return Err(Error::Range);
    }
    let walls = (area * profile.wall).min(volume);
    let used = walls + (volume - walls) * profile.infill;
    let mass = used / 1000.0 * material.density;
    let time = used / profile.flow + height / profile.layer_height * profile.layer_overhead;
    Ok(Estimate {
        volume: used,
        mass,
        cost: mass / 1000.0 * material.price,
        time,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    const PLA: Material = Material {
        density: 1.24,
        price: 20.0,
    };

    #[test]
    fn a_solid_cube_weighs_what_its_walls_and_infill_do() {
        // 20 mm cube: 8000 mm³, 2400 mm² of surface.
        let e = estimate(8000.0, 2400.0, 20.0, &Profile::default(), PLA).unwrap();
        let walls = 2400.0 * 1.2;
        let used = walls + (8000.0 - walls) * 0.2;
        assert!((e.volume - used).abs() < 1e-9);
        assert!((e.mass - used / 1000.0 * 1.24).abs() < 1e-9);
        assert!((e.cost - e.mass / 1000.0 * 20.0).abs() < 1e-9);
        assert!(e.time > used / 8.0);
    }

    #[test]
    fn a_thin_part_is_all_wall_and_full_infill_is_the_volume() {
        let thin = estimate(100.0, 1000.0, 1.0, &Profile::default(), PLA).unwrap();
        assert!((thin.volume - 100.0).abs() < 1e-9);
        let full = Profile {
            infill: 1.0,
            ..Profile::default()
        };
        let e = estimate(8000.0, 2400.0, 20.0, &full, PLA).unwrap();
        assert!((e.volume - 8000.0).abs() < 1e-9);
    }

    #[test]
    fn nonsense_is_refused() {
        assert_eq!(
            estimate(-1.0, 1.0, 1.0, &Profile::default(), PLA),
            Err(Error::Range)
        );
        let bad = Profile {
            infill: 2.0,
            ..Profile::default()
        };
        assert_eq!(estimate(1.0, 1.0, 1.0, &bad, PLA), Err(Error::Range));
    }
}
