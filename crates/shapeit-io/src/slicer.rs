//! 3MF for slicers (plan Д-17, Д-18): bodies with extruders, painted
//! triangles and modifier volumes, in the form PrusaSlicer reads and the
//! form OrcaSlicer and Bambu Studio read.

use shapeit_mesh::Soup;

use crate::threemf::package;
use crate::{Error, Result};

/// Which slicer reads the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    Prusa,
    Orca,
}

/// What a volume does in the print.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Part,
    Modifier,
    SupportBlocker,
    SupportEnforcer,
}

impl Role {
    fn prusa(self) -> &'static str {
        match self {
            Role::Part => "ModelPart",
            Role::Modifier => "ParameterModifier",
            Role::SupportBlocker => "SupportBlocker",
            Role::SupportEnforcer => "SupportEnforcer",
        }
    }

    fn orca(self) -> &'static str {
        match self {
            Role::Part => "normal_part",
            Role::Modifier => "modifier_part",
            Role::SupportBlocker => "support_blocker",
            Role::SupportEnforcer => "support_enforcer",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Volume {
    pub name: String,
    pub soup: Soup,
    pub role: Role,
    /// 1-based; 0 is the printer's first.
    pub extruder: u8,
    /// Painted triangles: the extruder of each, 0 for the volume's. Empty
    /// when nothing is painted.
    pub painted: Vec<u8>,
    /// Slicer settings of a modifier: `fill_density`, `perimeters`, ...
    pub settings: Vec<(String, String)>,
}

/// One object on the plate, made of volumes.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub name: String,
    pub volumes: Vec<Volume>,
}

/// The paint code of a whole triangle in extruder `n` (the triangle
/// selector's serialization).
fn paint(n: u8) -> Option<String> {
    match n {
        0 => None,
        1 => Some("4".into()),
        2 => Some("8".into()),
        n => Some(format!("{:X}C", n - 3)),
    }
}

const MAX_EXTRUDER: u8 = 16;

fn check(items: &[Item]) -> Result<()> {
    if items.iter().all(|i| i.volumes.is_empty()) {
        return Err(Error::new("nothing to export"));
    }
    for v in items.iter().flat_map(|i| &i.volumes) {
        if !v.soup.is_valid() || v.soup.triangles.is_empty() {
            return Err(Error::new(format!("\"{}\" has no usable mesh", v.name)));
        }
        if !v.painted.is_empty() && v.painted.len() != v.soup.triangles.len() {
            return Err(Error::new(format!("\"{}\": paint does not fit", v.name)));
        }
        if v.extruder > MAX_EXTRUDER || v.painted.iter().any(|&p| p > MAX_EXTRUDER) {
            return Err(Error::new(format!("\"{}\": no such extruder", v.name)));
        }
    }
    Ok(())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn vertices(soup: &Soup, out: &mut String) {
    for p in &soup.points {
        out.push_str(&format!(
            "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n",
            p[0] as f32, p[1] as f32, p[2] as f32
        ));
    }
}

fn triangles(volume: &Volume, base: u32, attribute: &str, out: &mut String) {
    for (i, t) in volume.soup.triangles.iter().enumerate() {
        out.push_str(&format!(
            "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"",
            t[0] + base,
            t[1] + base,
            t[2] + base
        ));
        if let Some(code) = volume.painted.get(i).and_then(|&p| paint(p)) {
            out.push_str(&format!(" {attribute}=\"{code}\""));
        }
        out.push_str("/>\n");
    }
}

fn header(namespaces: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"{namespaces}>\n<metadata name=\"Application\">ShapeIt</metadata>\n<resources>\n"
    )
}

fn footer(ids: &[u32], out: &mut String) {
    out.push_str("</resources>\n<build>\n");
    for id in ids {
        out.push_str(&format!("<item objectid=\"{id}\"/>\n"));
    }
    out.push_str("</build>\n</model>\n");
}

/// PrusaSlicer: one mesh per object; a side file cuts it into volumes.
fn prusa(items: &[Item]) -> Result<Vec<u8>> {
    let mut model = header(" xmlns:slic3rpe=\"http://schemas.slic3r.org/3mf/2017/06\"");
    let mut config = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let mut ids = Vec::new();
    for (i, item) in items.iter().filter(|i| !i.volumes.is_empty()).enumerate() {
        let id = i as u32 + 1;
        ids.push(id);
        model.push_str(&format!(
            "<object id=\"{id}\" type=\"model\" name=\"{}\"><mesh><vertices>\n",
            escape(&item.name)
        ));
        for v in &item.volumes {
            vertices(&v.soup, &mut model);
        }
        model.push_str("</vertices><triangles>\n");
        config.push_str(&format!(
            "<object id=\"{id}\">\n<metadata type=\"object\" key=\"name\" value=\"{}\"/>\n",
            escape(&item.name)
        ));
        let (mut base, mut first) = (0u32, 0usize);
        for v in &item.volumes {
            triangles(v, base, "slic3rpe:mmu_segmentation", &mut model);
            let last = first + v.soup.triangles.len() - 1;
            config.push_str(&format!("<volume firstid=\"{first}\" lastid=\"{last}\">\n"));
            let mut put = |key: &str, value: &str| {
                config.push_str(&format!(
                    "<metadata type=\"volume\" key=\"{}\" value=\"{}\"/>\n",
                    escape(key),
                    escape(value)
                ));
            };
            put("name", &v.name);
            put("volume_type", v.role.prusa());
            if v.role == Role::Modifier {
                put("modifier", "1");
            }
            if v.extruder > 0 {
                put("extruder", &v.extruder.to_string());
            }
            for (k, value) in &v.settings {
                put(k, value);
            }
            config.push_str("</volume>\n");
            base += v.soup.points.len() as u32;
            first = last + 1;
        }
        model.push_str("</triangles></mesh></object>\n");
        config.push_str("</object>\n");
    }
    footer(&ids, &mut model);
    config.push_str("</config>\n");
    package(
        &model,
        &[("Metadata/Slic3r_PE_model.config", config.as_bytes())],
    )
}

/// OrcaSlicer and Bambu Studio: each volume is an object, an assembly
/// object puts them together and a side file says what each is.
fn orca(items: &[Item]) -> Result<Vec<u8>> {
    let mut model = header(" xmlns:BambuStudio=\"http://schemas.bambulab.com/package/2021\"");
    let mut config = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let mut ids = Vec::new();
    let mut next = 1u32;
    for item in items.iter().filter(|i| !i.volumes.is_empty()) {
        let mut parts = Vec::new();
        for v in &item.volumes {
            let id = next;
            next += 1;
            parts.push(id);
            model.push_str(&format!(
                "<object id=\"{id}\" type=\"model\" name=\"{}\"><mesh><vertices>\n",
                escape(&v.name)
            ));
            vertices(&v.soup, &mut model);
            model.push_str("</vertices><triangles>\n");
            triangles(v, 0, "paint_color", &mut model);
            model.push_str("</triangles></mesh></object>\n");
        }
        let id = next;
        next += 1;
        ids.push(id);
        model.push_str(&format!(
            "<object id=\"{id}\" type=\"model\" name=\"{}\"><components>\n",
            escape(&item.name)
        ));
        for p in &parts {
            model.push_str(&format!("<component objectid=\"{p}\"/>\n"));
        }
        model.push_str("</components></object>\n");
        config.push_str(&format!(
            "<object id=\"{id}\">\n<metadata key=\"name\" value=\"{}\"/>\n",
            escape(&item.name)
        ));
        for (p, v) in parts.iter().zip(&item.volumes) {
            config.push_str(&format!(
                "<part id=\"{p}\" subtype=\"{}\">\n",
                v.role.orca()
            ));
            let mut put = |key: &str, value: &str| {
                config.push_str(&format!(
                    "<metadata key=\"{}\" value=\"{}\"/>\n",
                    escape(key),
                    escape(value)
                ));
            };
            put("name", &v.name);
            if v.extruder > 0 {
                put("extruder", &v.extruder.to_string());
            }
            for (k, value) in &v.settings {
                put(k, value);
            }
            config.push_str("</part>\n");
        }
        config.push_str("</object>\n");
    }
    footer(&ids, &mut model);
    config.push_str("</config>\n");
    package(
        &model,
        &[("Metadata/model_settings.config", config.as_bytes())],
    )
}

pub fn write(flavour: Flavour, items: &[Item]) -> Result<Vec<u8>> {
    check(items)?;
    match flavour {
        Flavour::Prusa => prusa(items),
        Flavour::Orca => orca(items),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::io::Read;

    use shapeit_mesh::shapes::cube;

    use super::*;

    fn entry(bytes: &[u8], name: &str) -> String {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut out = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
        out
    }

    fn plate() -> Item {
        let mut painted = vec![0; 12];
        painted[0] = 2;
        painted[1] = 4;
        Item {
            name: "Plate <1>".into(),
            volumes: vec![
                Volume {
                    name: "body".into(),
                    soup: cube([0.0; 3], [10.0; 3]),
                    extruder: 1,
                    painted,
                    ..Volume::default()
                },
                Volume {
                    name: "dense".into(),
                    soup: cube([1.0; 3], [3.0; 3]),
                    role: Role::Modifier,
                    settings: vec![("fill_density".into(), "80%".into())],
                    ..Volume::default()
                },
            ],
        }
    }

    #[test]
    fn prusa_cuts_one_mesh_into_volumes() {
        let bytes = write(Flavour::Prusa, &[plate()]).unwrap();
        let model = entry(&bytes, "3D/3dmodel.model");
        assert_eq!(model.matches("<vertex ").count(), 16);
        assert_eq!(model.matches("<triangle ").count(), 24);
        assert!(model.contains("slic3rpe:mmu_segmentation=\"8\""));
        assert!(model.contains("slic3rpe:mmu_segmentation=\"1C\""));
        assert!(model.contains("Plate &lt;1&gt;"));
        let config = entry(&bytes, "Metadata/Slic3r_PE_model.config");
        assert!(config.contains("firstid=\"0\" lastid=\"11\""));
        assert!(config.contains("firstid=\"12\" lastid=\"23\""));
        assert!(config.contains("ParameterModifier"));
        assert!(config.contains("fill_density\" value=\"80%\""));
    }

    #[test]
    fn orca_assembles_parts() {
        let bytes = write(Flavour::Orca, &[plate()]).unwrap();
        let model = entry(&bytes, "3D/3dmodel.model");
        assert_eq!(model.matches("<component ").count(), 2);
        assert!(model.contains("paint_color=\"8\""));
        assert!(model.contains("<item objectid=\"3\"/>"));
        let config = entry(&bytes, "Metadata/model_settings.config");
        assert!(config.contains("subtype=\"modifier_part\""));
        assert!(config.contains("subtype=\"normal_part\""));
    }

    #[test]
    fn the_geometry_still_reads_as_a_3mf() {
        for flavour in [Flavour::Prusa, Flavour::Orca] {
            let bytes = write(flavour, &[plate()]).unwrap();
            let back = crate::threemf::read(&bytes).unwrap();
            assert_eq!(back[0].soup.triangles.len(), 24);
        }
    }

    #[test]
    fn what_cannot_be_printed_is_refused() {
        assert!(write(Flavour::Prusa, &[]).is_err());
        let mut wrong = plate();
        wrong.volumes[0].painted.pop();
        assert!(write(Flavour::Orca, &[wrong]).is_err());
        let mut many = plate();
        many.volumes[0].extruder = 99;
        assert!(write(Flavour::Orca, &[many]).is_err());
    }
}
