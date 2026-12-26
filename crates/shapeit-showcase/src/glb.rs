//! Bodies as binary glTF with their materials (plan Д-14, Д-38): one node
//! per body under a root that turns the millimetres and Z-up of ShapeIt
//! into the metres and Y-up of glTF, so AR shows the part at its real size.
//! Positions stay millimetres in the buffer; the HTML viewer reads them as
//! they are.

use serde_json::{Value, json};

use crate::ShownBody;

const GLB_MAGIC: u32 = 0x4654_6C67;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BIN_CHUNK: u32 = 0x004E_4942;

/// The root node: millimetres to metres, Z up to Y up.
const ROOT_ROTATION: [f64; 4] = [
    -std::f64::consts::FRAC_1_SQRT_2,
    0.0,
    0.0,
    std::f64::consts::FRAC_1_SQRT_2,
];

fn pad4(v: &mut Vec<u8>, with: u8) {
    while !v.len().is_multiple_of(4) {
        v.push(with);
    }
}

fn linear(c: u8) -> f64 {
    let v = f64::from(c) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

struct Writer {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Writer {
    fn floats(&mut self, data: &[[f32; 3]], target: u32, bounds: bool) -> usize {
        let start = self.bin.len();
        for p in data {
            for v in p {
                self.bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        self.views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": self.bin.len() - start, "target": target}));
        let mut accessor = json!({
            "bufferView": self.views.len() - 1, "componentType": 5126,
            "count": data.len(), "type": "VEC3",
        });
        if bounds {
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for p in data {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            if data.is_empty() {
                lo = [0.0; 3];
                hi = [0.0; 3];
            }
            accessor["min"] = json!(lo);
            accessor["max"] = json!(hi);
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn indices(&mut self, data: &[u32]) -> usize {
        let start = self.bin.len();
        for v in data {
            self.bin.extend_from_slice(&v.to_le_bytes());
        }
        self.views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": self.bin.len() - start, "target": 34963}));
        self.accessors.push(json!({
            "bufferView": self.views.len() - 1, "componentType": 5125,
            "count": data.len(), "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }
}

/// `bodies` as a `.glb`. With `edges`, each body's edges go along as a
/// second primitive of lines, and the node's `extras` say which segments
/// make each edge, for measuring in the viewer.
pub fn write(bodies: &[ShownBody], edges: bool) -> Vec<u8> {
    let mut w = Writer {
        bin: Vec::new(),
        views: Vec::new(),
        accessors: Vec::new(),
    };
    let mut meshes = Vec::new();
    let mut materials = Vec::new();
    let mut nodes = vec![json!({
        "name": "ShapeIt",
        "rotation": ROOT_ROTATION,
        "scale": [0.001, 0.001, 0.001],
        "children": (1..=bodies.len()).collect::<Vec<_>>(),
    })];
    for body in bodies {
        let mesh = &body.mesh;
        let look = &body.look;
        let [r, g, b] = look.colour;
        let opaque = look.opacity >= 0.999;
        let mut material = json!({
            "name": body.material,
            "pbrMetallicRoughness": {
                "baseColorFactor": [linear(r), linear(g), linear(b), f64::from(look.opacity)],
                "metallicFactor": look.metallic,
                "roughnessFactor": look.roughness,
            },
            "doubleSided": false,
        });
        if !opaque {
            material["alphaMode"] = json!("BLEND");
        }
        materials.push(material);
        let position = w.floats(&mesh.positions, 34962, true);
        let normal = w.floats(&mesh.normals, 34962, false);
        let index = w.indices(&mesh.indices);
        let mut primitives = vec![json!({
            "attributes": {"POSITION": position, "NORMAL": normal},
            "indices": index,
            "material": materials.len() - 1,
        })];
        let mut extras = json!({
            "volume": body.volume,
            "mass": body.mass,
            "material": body.material,
        });
        if edges && !mesh.edges.is_empty() {
            let mut points = Vec::new();
            let mut ranges = Vec::new();
            for line in &mesh.edges {
                let start = points.len() / 2;
                for pair in line.windows(2) {
                    points.push(pair[0]);
                    points.push(pair[1]);
                }
                ranges.push([start, points.len() / 2 - start]);
            }
            let position = w.floats(&points, 34962, true);
            primitives.push(json!({"attributes": {"POSITION": position}, "mode": 1}));
            extras["edges"] = json!(ranges);
        }
        meshes.push(json!({"name": body.name, "primitives": primitives}));
        nodes.push(json!({"name": body.name, "mesh": meshes.len() - 1, "extras": extras}));
    }
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "ShapeIt"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": nodes,
        "accessors": w.accessors,
        "bufferViews": w.views,
        "buffers": [{"byteLength": w.bin.len()}],
    });
    if !meshes.is_empty() {
        doc["meshes"] = json!(meshes);
        doc["materials"] = json!(materials);
    }
    let mut text = serde_json::to_vec(&doc).unwrap_or_default();
    pad4(&mut text, b' ');
    let mut bin = w.bin;
    pad4(&mut bin, 0);
    let total = 12 + 8 + text.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    for v in [GLB_MAGIC, 2, total as u32, text.len() as u32, JSON_CHUNK] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&text);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&BIN_CHUNK.to_le_bytes());
    out.extend_from_slice(&bin);
    out
}

/// Checks the structure of a `.glb`: header, chunks, and that every
/// accessor fits its buffer view and every view the buffer. The check a
/// validator would make of what this module writes.
pub fn check(bytes: &[u8]) -> Result<Value, String> {
    let u32_at = |o: usize| {
        bytes
            .get(o..o + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
            .ok_or_else(|| "the file is cut short".to_string())
    };
    if u32_at(0)? != GLB_MAGIC || u32_at(4)? != 2 {
        return Err("not a glTF 2.0 binary".into());
    }
    if u32_at(8)? as usize != bytes.len() {
        return Err("the length in the header is wrong".into());
    }
    let json_len = u32_at(12)? as usize;
    if u32_at(16)? != JSON_CHUNK || !json_len.is_multiple_of(4) {
        return Err("the first chunk is not JSON".into());
    }
    let json: Value = serde_json::from_slice(&bytes[20..20 + json_len])
        .map_err(|e| format!("the JSON chunk does not parse: {e}"))?;
    let bin_at = 20 + json_len;
    let bin_len = u32_at(bin_at)? as usize;
    if u32_at(bin_at + 4)? != BIN_CHUNK || bin_at + 8 + bin_len != bytes.len() {
        return Err("the binary chunk is wrong".into());
    }
    let size = |t: &str| match t {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        _ => 0,
    };
    let views = json["bufferViews"].as_array().cloned().unwrap_or_default();
    for view in &views {
        let end =
            view["byteOffset"].as_u64().unwrap_or(0) + view["byteLength"].as_u64().unwrap_or(0);
        if end as usize > bin_len {
            return Err("a buffer view goes past the buffer".into());
        }
    }
    for accessor in json["accessors"].as_array().cloned().unwrap_or_default() {
        let Some(view) = views.get(accessor["bufferView"].as_u64().unwrap_or(u64::MAX) as usize)
        else {
            return Err("an accessor has no buffer view".into());
        };
        let n = accessor["count"].as_u64().unwrap_or(0)
            * size(accessor["type"].as_str().unwrap_or(""))
            * 4;
        if n > view["byteLength"].as_u64().unwrap_or(0) {
            return Err("an accessor goes past its view".into());
        }
    }
    Ok(json)
}
