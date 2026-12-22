//! 3MF: a ZIP with the model as XML. Read: every item of the build, with
//! its components and transforms, scaled to millimetres. Written: one
//! object per part, in millimetres.

use std::io::{Cursor, Read, Write};

use shapeit_mesh::Soup;

use crate::{Error, MAX_ENTRY, MAX_TRIANGLES, Named, Result};

const MODEL_REL: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";

type Transform = [f64; 12];
const IDENTITY: Transform = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

fn parse_transform(s: Option<&str>) -> Result<Transform> {
    let Some(s) = s else { return Ok(IDENTITY) };
    let v: Vec<f64> = s
        .split_whitespace()
        .map(|w| w.parse::<f64>())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| Error::new(format!("bad transform «{s}»")))?;
    v.try_into()
        .map_err(|_| Error::new("a transform needs twelve numbers"))
}

/// `a` then `b` (3MF uses row vectors: p' = p · M).
fn then(a: &Transform, b: &Transform) -> Transform {
    let m = |t: &Transform, r: usize, c: usize| t[r * 3 + c];
    let mut out = [0.0; 12];
    for r in 0..4 {
        for c in 0..3 {
            let mut s = 0.0;
            for k in 0..3 {
                s += m(a, r, k) * m(b, k, c);
            }
            if r == 3 {
                s += m(b, 3, c);
            }
            out[r * 3 + c] = s;
        }
    }
    out
}

fn apply(t: &Transform, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|c| p[0] * t[c] + p[1] * t[3 + c] + p[2] * t[6 + c] + t[9 + c])
}

fn entry(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Vec<u8>> {
    let name = name.trim_start_matches('/');
    let mut file = zip
        .by_name(name)
        .map_err(|_| Error::new(format!("the 3MF has no {name}")))?;
    let mut out = Vec::new();
    file.by_ref()
        .take(MAX_ENTRY as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| Error::new(format!("reading {name}: {e}")))?;
    if out.len() > MAX_ENTRY {
        return Err(Error::new(format!(
            "{name} is larger than {} MiB",
            MAX_ENTRY >> 20
        )));
    }
    Ok(out)
}

struct Object {
    name: String,
    mesh: Soup,
    components: Vec<(String, Transform)>,
}

pub fn read(bytes: &[u8]) -> Result<Vec<Named>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| Error::new(format!("not a 3MF (ZIP) file: {e}")))?;
    // The model named by the package's relationships, or the usual one.
    let model_name = entry(&mut zip, "_rels/.rels")
        .ok()
        .and_then(|rels| {
            let text = String::from_utf8(rels).ok()?;
            let doc = roxmltree::Document::parse(&text).ok()?;
            doc.descendants()
                .find(|n| n.attribute("Type") == Some(MODEL_REL))
                .and_then(|n| n.attribute("Target"))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "3D/3dmodel.model".to_owned());
    let model = entry(&mut zip, &model_name)?;
    let text = String::from_utf8(model).map_err(|_| Error::new("the 3MF model is not UTF-8"))?;
    let doc = roxmltree::Document::parse(&text)
        .map_err(|e| Error::new(format!("the 3MF model is not XML: {e}")))?;
    let root = doc.root_element();
    let unit = match root.attribute("unit").unwrap_or("millimeter") {
        "micron" => 0.001,
        "millimeter" => 1.0,
        "centimeter" => 10.0,
        "inch" => 25.4,
        "foot" => 304.8,
        "meter" => 1000.0,
        other => return Err(Error::new(format!("unknown 3MF unit {other}"))),
    };
    let mut objects: std::collections::HashMap<String, Object> = Default::default();
    let mut total = 0usize;
    for obj in root.descendants().filter(|n| n.has_tag_name("object")) {
        let Some(id) = obj.attribute("id") else {
            continue;
        };
        let mut mesh = Soup::default();
        let mut components = Vec::new();
        for n in obj.descendants() {
            match n.tag_name().name() {
                "vertex" => {
                    let c = |a: &str| -> Result<f64> {
                        n.attribute(a).and_then(|v| v.parse().ok()).ok_or_else(|| {
                            Error::new(format!("a vertex of object {id} has no {a}"))
                        })
                    };
                    mesh.points.push([c("x")?, c("y")?, c("z")?]);
                }
                "triangle" => {
                    let c = |a: &str| -> Result<u32> {
                        n.attribute(a).and_then(|v| v.parse().ok()).ok_or_else(|| {
                            Error::new(format!("a triangle of object {id} has no {a}"))
                        })
                    };
                    mesh.triangles.push([c("v1")?, c("v2")?, c("v3")?]);
                    total += 1;
                    if total > MAX_TRIANGLES {
                        return Err(Error::too_large(total));
                    }
                }
                "component" => {
                    if let Some(o) = n.attribute("objectid") {
                        components.push((o.to_owned(), parse_transform(n.attribute("transform"))?));
                    }
                }
                _ => {}
            }
        }
        if !mesh.is_valid() {
            return Err(Error::new(format!(
                "object {id} names points it does not have"
            )));
        }
        objects.insert(
            id.to_owned(),
            Object {
                name: obj.attribute("name").unwrap_or("").to_owned(),
                mesh,
                components,
            },
        );
    }
    let mut out = Vec::new();
    let items: Vec<(String, Transform)> = root
        .descendants()
        .filter(|n| n.has_tag_name("item"))
        .filter_map(|n| {
            let id = n.attribute("objectid")?.to_owned();
            Some(parse_transform(n.attribute("transform")).map(|t| (id, t)))
        })
        .collect::<Result<_>>()?;
    for (k, (id, t)) in items.iter().enumerate() {
        let mut soup = Soup::default();
        gather(&objects, id, t, 0, &mut soup)?;
        if soup.triangles.is_empty() {
            continue;
        }
        for p in &mut soup.points {
            *p = p.map(|v| v * unit);
        }
        let name = objects
            .get(id)
            .map(|o| o.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Part {}", k + 1));
        out.push(Named { name, soup });
    }
    if out.is_empty() {
        return Err(Error::new("the 3MF build has no meshes"));
    }
    Ok(out)
}

fn gather(
    objects: &std::collections::HashMap<String, Object>,
    id: &str,
    t: &Transform,
    depth: usize,
    into: &mut Soup,
) -> Result<()> {
    if depth > 16 {
        return Err(Error::new(
            "components of the 3MF go too deep or round in a circle",
        ));
    }
    let obj = objects
        .get(id)
        .ok_or_else(|| Error::new(format!("the 3MF names object {id} that it does not have")))?;
    let base = into.points.len() as u32;
    into.points
        .extend(obj.mesh.points.iter().map(|&p| apply(t, p)));
    into.triangles
        .extend(obj.mesh.triangles.iter().map(|tr| tr.map(|v| v + base)));
    if into.triangles.len() > MAX_TRIANGLES {
        return Err(Error::too_large(into.triangles.len()));
    }
    for (child, ct) in &obj.components {
        gather(objects, child, &then(ct, t), depth + 1, into)?;
    }
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The model XML of `parts`; `extra` goes inside each `<object>` element's
/// attributes (for later extensions such as colours).
pub fn model_xml(parts: &[Named]) -> String {
    let mut s = String::with_capacity(1 << 16);
    s.push_str(&format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"{CORE}\">\n<metadata name=\"Application\">ShapeIt</metadata>\n<resources>\n"
    ));
    for (i, part) in parts.iter().enumerate() {
        s.push_str(&format!(
            "<object id=\"{}\" type=\"model\" name=\"{}\"><mesh><vertices>\n",
            i + 1,
            xml_escape(&part.name)
        ));
        for p in &part.soup.points {
            s.push_str(&format!(
                "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n",
                p[0] as f32, p[1] as f32, p[2] as f32
            ));
        }
        s.push_str("</vertices><triangles>\n");
        for t in &part.soup.triangles {
            s.push_str(&format!(
                "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n",
                t[0], t[1], t[2]
            ));
        }
        s.push_str("</triangles></mesh></object>\n");
    }
    s.push_str("</resources>\n<build>\n");
    for i in 0..parts.len() {
        s.push_str(&format!("<item objectid=\"{}\"/>\n", i + 1));
    }
    s.push_str("</build>\n</model>\n");
    s
}

/// A 3MF package holding `model` and any `extra` entries.
pub fn package(model: &str, extra: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        let mut put = |name: &str, data: &[u8]| -> Result<()> {
            zip.start_file(name, options)
                .and_then(|()| zip.write_all(data).map_err(Into::into))
                .map_err(|e| Error::new(format!("writing {name}: {e}")))
        };
        put(
            "[Content_Types].xml",
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/><Default Extension="config" ContentType="text/xml"/></Types>
"#,
        )?;
        put(
            "_rels/.rels",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"{MODEL_REL}\"/></Relationships>\n"
            )
            .as_bytes(),
        )?;
        put("3D/3dmodel.model", model.as_bytes())?;
        for (name, data) in extra {
            put(name, data)?;
        }
        zip.finish()
            .map_err(|e| Error::new(format!("finishing the 3MF: {e}")))?;
    }
    Ok(out.into_inner())
}

pub fn write(parts: &[Named]) -> Result<Vec<u8>> {
    package(&model_xml(parts), &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::tetra;

    #[test]
    fn parts_and_names_come_back() {
        let mut b = tetra();
        b.name = "Крышка & <низ>".into();
        let bytes = write(&[tetra(), b]).unwrap_or_default();
        let back = read(&bytes).unwrap_or_default();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].name, "Крышка & <низ>");
        assert_eq!(back[0].soup, tetra().soup);
        assert_eq!(write(&[tetra()]).ok(), write(&[tetra()]).ok());
    }

    #[test]
    fn components_inches_and_transforms() {
        let model = r#"<?xml version="1.0"?>
<model unit="inch" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources>
<object id="1" type="model"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
<triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>
<object id="2" type="model" name="Pair"><components><component objectid="1"/><component objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 2"/></components></object>
</resources><build><item objectid="2" transform="1 0 0 0 1 0 0 0 1 10 0 0"/></build></model>"#;
        let bytes = package(model, &[]).unwrap_or_default();
        let back = read(&bytes).unwrap_or_default();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "Pair");
        assert_eq!(back[0].soup.triangles.len(), 2);
        assert_eq!(back[0].soup.points[4], [11.0 * 25.4, 0.0, 2.0 * 25.4]);
    }

    #[test]
    fn loops_and_rubbish_are_refused() {
        let model = r#"<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources>
<object id="1"><components><component objectid="1"/></components></object></resources><build><item objectid="1"/></build></model>"#;
        assert!(read(&package(model, &[]).unwrap_or_default()).is_err());
        assert!(read(b"PK nonsense").is_err());
    }
}
