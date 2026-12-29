//! IFC4 export (plan phase 14): a building of storeys with its elements,
//! each with a triangulated shape. Sizes in mm.

use std::fmt::Write as _;

/// What an element is in IFC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Wall,
    Door,
    Window,
    Slab,
    Roof,
    Stair,
    /// A body that is none of the above.
    Other,
}

impl Class {
    fn entity(self) -> &'static str {
        match self {
            Class::Wall => "IFCWALL",
            Class::Door => "IFCDOOR",
            Class::Window => "IFCWINDOW",
            Class::Slab => "IFCSLAB",
            Class::Roof => "IFCROOF",
            Class::Stair => "IFCSTAIR",
            Class::Other => "IFCBUILDINGELEMENTPROXY",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub class: Class,
    pub name: String,
    /// Which storey of [`Building::storeys`] it stands on.
    pub storey: usize,
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Height and width of a door or window.
    pub opening: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Storey {
    pub name: String,
    pub elevation: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    pub name: String,
    pub storeys: Vec<Storey>,
    pub elements: Vec<Element>,
}

/// A STEP string: quotes doubled, everything outside ASCII as `\X2\`.
fn text(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            _ => {
                out.push_str("\\X2\\");
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "{unit:04X}");
                }
                out.push_str("\\X0\\");
            }
        }
    }
    out.push('\'');
    out
}

/// A number as STEP writes reals: always with a point.
fn real(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let mut out = format!("{v:.4}");
    while out.ends_with('0') {
        out.pop();
    }
    out
}

/// The 22 characters of an IFC identifier, the same for the same `seed`.
fn guid(seed: u64) -> String {
    const DIGITS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    // Two rounds of splitmix64 spread neighbouring seeds apart.
    let mix = |mut x: u64| {
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    };
    let mut value = (u128::from(mix(seed)) << 64) | u128::from(mix(!seed));
    let mut out = [0u8; 22];
    for slot in out.iter_mut().rev() {
        #[allow(clippy::cast_possible_truncation)]
        let low = (value % 64) as usize;
        *slot = DIGITS[low];
        value /= 64;
    }
    // 22 digits hold 132 bits, so the first is at most 3, as IFC requires.
    out.iter().map(|b| char::from(*b)).collect()
}

struct File {
    lines: String,
    last: usize,
    seed: u64,
}

impl File {
    fn add(&mut self, entity: &str) -> usize {
        self.last += 1;
        let _ = writeln!(self.lines, "#{}={entity};", self.last);
        self.last
    }

    /// An entity that starts with an identifier and a name.
    fn rooted(&mut self, entity: &str, name: &str, rest: &str) -> usize {
        self.seed += 1;
        let line = format!("{entity}('{}',$,{},{rest})", guid(self.seed), text(name));
        self.add(&line)
    }
}

fn list(ids: &[usize]) -> String {
    let items: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", items.join(","))
}

/// The building as an IFC4 file.
pub fn write(building: &Building) -> String {
    let mut f = File {
        lines: String::new(),
        last: 0,
        seed: 0,
    };
    let origin = f.add("IFCCARTESIANPOINT((0.,0.,0.))");
    let axes = f.add(&format!("IFCAXIS2PLACEMENT3D(#{origin},$,$)"));
    let context = f.add(&format!(
        "IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,0.01,#{axes},$)"
    ));
    let length = f.add("IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)");
    let angle = f.add("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)");
    let units = f.add(&format!("IFCUNITASSIGNMENT((#{length},#{angle}))"));
    let placement = f.add(&format!("IFCLOCALPLACEMENT($,#{axes})"));

    let project = f.rooted(
        "IFCPROJECT",
        &building.name,
        &format!("$,$,$,$,(#{context}),#{units}"),
    );
    let site = f.rooted(
        "IFCSITE",
        "Site",
        &format!("$,$,#{placement},$,$,.ELEMENT.,$,$,$,$,$"),
    );
    let house = f.rooted(
        "IFCBUILDING",
        &building.name,
        &format!("$,$,#{placement},$,$,.ELEMENT.,$,$,$"),
    );
    let storeys: Vec<usize> = building
        .storeys
        .iter()
        .map(|s| {
            let rest = format!("$,$,#{placement},$,$,.ELEMENT.,{}", real(s.elevation));
            f.rooted("IFCBUILDINGSTOREY", &s.name, &rest)
        })
        .collect();
    f.rooted("IFCRELAGGREGATES", "", &format!("$,#{project},(#{site})"));
    f.rooted("IFCRELAGGREGATES", "", &format!("$,#{site},(#{house})"));
    if !storeys.is_empty() {
        let rest = format!("$,#{house},{}", list(&storeys));
        f.rooted("IFCRELAGGREGATES", "", &rest);
    }

    let mut contained: Vec<Vec<usize>> = vec![Vec::new(); storeys.len()];
    for element in &building.elements {
        let points: Vec<String> = element
            .points
            .iter()
            .map(|p| format!("({},{},{})", real(p[0]), real(p[1]), real(p[2])))
            .collect();
        let points = f.add(&format!("IFCCARTESIANPOINTLIST3D(({}))", points.join(",")));
        let faces: Vec<String> = element
            .triangles
            .iter()
            .map(|t| format!("({},{},{})", t[0] + 1, t[1] + 1, t[2] + 1))
            .collect();
        let set = f.add(&format!(
            "IFCTRIANGULATEDFACESET(#{points},$,.T.,({}),$)",
            faces.join(",")
        ));
        let shape = f.add(&format!(
            "IFCSHAPEREPRESENTATION(#{context},'Body','Tessellation',(#{set}))"
        ));
        let definition = f.add(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape}))"));
        let mut rest = format!("$,$,#{placement},#{definition},$");
        match element.class {
            Class::Door | Class::Window => {
                let (height, width) = element.opening.unwrap_or_default();
                let _ = write!(rest, ",{},{},$,$,$", real(height), real(width));
            }
            _ => rest.push_str(",$"),
        }
        let id = f.rooted(element.class.entity(), &element.name, &rest);
        if let Some(of) = contained.get_mut(element.storey) {
            of.push(id);
        }
    }
    for (storey, elements) in storeys.iter().zip(&contained) {
        if !elements.is_empty() {
            let rest = format!("$,{},#{storey}", list(elements));
            f.rooted("IFCRELCONTAINEDINSPATIALSTRUCTURE", "", &rest);
        }
    }

    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1');\nFILE_NAME({},'',(''),(''),'ShapeIt','ShapeIt','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        text(&format!("{}.ifc", building.name)),
        f.lines
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn triangle(class: Class, name: &str) -> Element {
        Element {
            class,
            name: name.into(),
            storey: 0,
            points: vec![[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 0.5, 0.0]],
            triangles: vec![[0, 1, 2]],
            opening: (class == Class::Door).then_some((2100.0, 900.0)),
        }
    }

    #[test]
    fn every_reference_is_defined_and_the_parts_of_the_building_are_there() {
        let file = write(&Building {
            name: "Дом 'А'".into(),
            storeys: vec![Storey {
                name: "1".into(),
                elevation: 0.0,
            }],
            elements: vec![triangle(Class::Wall, "Wall"), triangle(Class::Door, "Door")],
        });
        assert!(file.starts_with("ISO-10303-21;") && file.ends_with("END-ISO-10303-21;\n"));
        for entity in [
            "IFCPROJECT",
            "IFCBUILDINGSTOREY",
            "IFCWALL(",
            "IFCDOOR(",
            "2100.,900.",
        ] {
            assert!(file.contains(entity), "{entity}");
        }
        assert!(file.contains("\\X2\\0414\\X0\\") && file.contains("''"));
        assert!(file.is_ascii());
        let defined = file.lines().filter(|l| l.starts_with('#')).count();
        for (_, after) in file.match_indices('#').map(|(i, _)| (i, &file[i + 1..])) {
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            let id: usize = digits.parse().unwrap();
            assert!(id >= 1 && id <= defined, "#{id}");
        }
    }

    #[test]
    fn identifiers_are_22_characters_and_differ() {
        let ids: std::collections::BTreeSet<String> = (0..500).map(guid).collect();
        assert_eq!(ids.len(), 500);
        assert!(
            ids.iter()
                .all(|g| g.len() == 22 && g.starts_with(['0', '1', '2', '3']))
        );
    }
}
