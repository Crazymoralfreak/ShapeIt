//! glTF 2.0: written as one binary `.glb` (a mesh per part, millimetres
//! turned into the metres and y-up of glTF by the root node), read from
//! `.glb` or from `.gltf` with its buffers embedded or beside it.

use base64::Engine;
use serde_json::{Value, json};
use shapeit_mesh::Soup;

use crate::{Error, MAX_TRIANGLES, Named, Result};

const GLB_MAGIC: u32 = 0x4654_6C67;
const JSON_CHUNK: u32 = 0x4E4F_534A;
const BIN_CHUNK: u32 = 0x004E_4942;

/// The root node: millimetres to metres, z-up to y-up.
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

/// A `.glb` of the parts, each a grey mesh without normals (viewers shade
/// it flat, as a part should look).
pub fn write(parts: &[Named]) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = vec![json!({
        "name": "ShapeIt",
        "rotation": ROOT_ROTATION,
        "scale": [0.001, 0.001, 0.001],
        "children": (1..=parts.len()).collect::<Vec<_>>(),
    })];
    for part in parts {
        let (lo, hi) = shapeit_mesh::bounds(&part.soup.points).unwrap_or(([0.0; 3], [0.0; 3]));
        let start = bin.len();
        for p in &part.soup.points {
            for v in p {
                bin.extend_from_slice(&(*v as f32).to_le_bytes());
            }
        }
        views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34962}));
        accessors.push(json!({
            "bufferView": views.len() - 1, "componentType": 5126, "count": part.soup.points.len(),
            "type": "VEC3", "min": lo.map(|v| v as f32), "max": hi.map(|v| v as f32),
        }));
        let start = bin.len();
        for t in &part.soup.triangles {
            for v in t {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34963}));
        accessors.push(json!({
            "bufferView": views.len() - 1, "componentType": 5125,
            "count": part.soup.triangles.len() * 3, "type": "SCALAR",
        }));
        meshes.push(json!({
            "name": part.name,
            "primitives": [{"attributes": {"POSITION": accessors.len() - 2}, "indices": accessors.len() - 1, "material": 0}],
        }));
        nodes.push(json!({"name": part.name, "mesh": meshes.len() - 1}));
    }
    let doc = json!({
        "asset": {"version": "2.0", "generator": "ShapeIt"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": [{"name": "Part", "pbrMetallicRoughness": {"baseColorFactor": [0.72, 0.74, 0.78, 1.0], "metallicFactor": 0.1, "roughnessFactor": 0.6}}],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}],
    });
    let mut text = serde_json::to_vec(&doc).unwrap_or_default();
    pad4(&mut text, b' ');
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

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Reads a `.glb`, or a `.gltf` whose external buffers `resolve` gives.
pub fn read(bytes: &[u8], resolve: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Vec<Named>> {
    let (doc, bin) = if u32_at(bytes, 0) == Some(GLB_MAGIC) {
        let json_len = u32_at(bytes, 12).ok_or_else(|| Error::new("the GLB ends early"))? as usize;
        if u32_at(bytes, 16) != Some(JSON_CHUNK) {
            return Err(Error::new("the GLB does not start with JSON"));
        }
        let json = bytes
            .get(20..20usize.saturating_add(json_len))
            .ok_or_else(|| Error::new("the GLB's JSON is cut off"))?;
        let at = 20 + json_len;
        let bin = match (u32_at(bytes, at), u32_at(bytes, at + 4)) {
            (Some(len), Some(BIN_CHUNK)) => {
                bytes.get(at + 8..at + 8 + len as usize).map(<[u8]>::to_vec)
            }
            _ => None,
        };
        let doc: Value =
            serde_json::from_slice(json).map_err(|e| Error::new(format!("bad glTF JSON: {e}")))?;
        (doc, bin)
    } else {
        let doc: Value =
            serde_json::from_slice(bytes).map_err(|e| Error::new(format!("not glTF: {e}")))?;
        (doc, None)
    };
    let buffers: Vec<Vec<u8>> = doc["buffers"]
        .as_array()
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(i, b)| match b["uri"].as_str() {
                    None if i == 0 => bin
                        .clone()
                        .ok_or_else(|| Error::new("the GLB has no binary chunk")),
                    None => Err(Error::new("a buffer has no data")),
                    Some(uri) => match uri.strip_prefix("data:") {
                        Some(rest) => {
                            let data = rest.split_once(";base64,").map(|x| x.1).unwrap_or("");
                            base64::engine::general_purpose::STANDARD
                                .decode(data)
                                .map_err(|_| Error::new("a buffer's data is not base64"))
                        }
                        None => resolve(uri)
                            .ok_or_else(|| Error::new(format!("the buffer {uri} is missing"))),
                    },
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    let reader = Accessors {
        doc: &doc,
        buffers: &buffers,
    };
    let mut out = Vec::new();
    let mut total = 0;
    let scene = doc["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<usize> = doc["scenes"][scene]["nodes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().map(|v| v as usize))
                .collect()
        })
        .unwrap_or_else(|| (0..doc["nodes"].as_array().map_or(0, Vec::len)).collect());
    // glTF is in metres with y up; ShapeIt is in millimetres with z up.
    let to_shapeit: M4 = [
        [1000.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, -1000.0, 0.0],
        [0.0, 1000.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let mut stack: Vec<(usize, M4, usize)> = roots.iter().map(|&n| (n, to_shapeit, 0)).collect();
    while let Some((n, parent, depth)) = stack.pop() {
        if depth > 64 {
            return Err(Error::new(
                "the glTF nodes go too deep or round in a circle",
            ));
        }
        let node = &doc["nodes"][n];
        let m = mul(&parent, &local(node));
        if let Some(mesh) = node["mesh"].as_u64() {
            let mesh = &doc["meshes"][mesh as usize];
            let mut soup = Soup::default();
            for prim in mesh["primitives"].as_array().into_iter().flatten() {
                if prim["mode"].as_u64().unwrap_or(4) != 4 {
                    continue;
                }
                let Some(pos) = prim["attributes"]["POSITION"].as_u64() else {
                    continue;
                };
                let points = reader.floats(pos as usize, 3)?;
                let base = soup.points.len() as u32;
                let count = points.len() / 3;
                soup.points.extend(
                    points
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|p| transform(&m, [p[0], p[1], p[2]])),
                );
                let indices = match prim["indices"].as_u64() {
                    Some(i) => reader.indices(i as usize)?,
                    None => (0..count as u32).collect(),
                };
                if indices.iter().any(|&i| i as usize >= count) {
                    return Err(Error::new("a glTF index names a point that does not exist"));
                }
                total += indices.len() / 3;
                if total > MAX_TRIANGLES {
                    return Err(Error::too_large(total));
                }
                soup.triangles.extend(
                    indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
                );
            }
            if determinant(&m) < 0.0 {
                for t in &mut soup.triangles {
                    t.swap(1, 2);
                }
            }
            if !soup.triangles.is_empty() {
                let name = node["name"]
                    .as_str()
                    .or_else(|| mesh["name"].as_str())
                    .map_or_else(|| format!("Part {}", out.len() + 1), str::to_owned);
                out.push(Named { name, soup });
            }
        }
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(c) = child.as_u64() {
                stack.push((c as usize, m, depth + 1));
            }
        }
    }
    if out.is_empty() {
        return Err(Error::new("the glTF has no triangle meshes"));
    }
    Ok(out)
}

type M4 = [[f64; 4]; 4];

fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

fn transform(m: &M4, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

fn determinant(m: &M4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

/// A node's own transform: its matrix, or translation × rotation × scale.
fn local(node: &Value) -> M4 {
    let nums = |v: &Value| -> Vec<f64> {
        v.as_array()
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default()
    };
    let m = nums(&node["matrix"]);
    if m.len() == 16 {
        // Column-major.
        return std::array::from_fn(|r| std::array::from_fn(|c| m[c * 4 + r]));
    }
    let t = nums(&node["translation"]);
    let q = nums(&node["rotation"]);
    let s = nums(&node["scale"]);
    let t = if t.len() == 3 {
        [t[0], t[1], t[2]]
    } else {
        [0.0; 3]
    };
    let s = if s.len() == 3 {
        [s[0], s[1], s[2]]
    } else {
        [1.0; 3]
    };
    let [x, y, z, w] = if q.len() == 4 {
        [q[0], q[1], q[2], q[3]]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let r = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    std::array::from_fn(|row| {
        if row == 3 {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            [r[row][0] * s[0], r[row][1] * s[1], r[row][2] * s[2], t[row]]
        }
    })
}

struct Accessors<'a> {
    doc: &'a Value,
    buffers: &'a [Vec<u8>],
}

impl Accessors<'_> {
    /// The bytes of each element of an accessor.
    fn elements(&self, index: usize, size: usize, count_per: usize) -> Result<Vec<&[u8]>> {
        let acc = &self.doc["accessors"][index];
        let count = acc["count"]
            .as_u64()
            .ok_or_else(|| Error::new("an accessor has no count"))? as usize;
        let view =
            &self.doc["bufferViews"][acc["bufferView"].as_u64().unwrap_or(u64::MAX) as usize];
        let buffer = self
            .buffers
            .get(view["buffer"].as_u64().unwrap_or(u64::MAX) as usize)
            .ok_or_else(|| Error::new("an accessor's buffer is missing"))?;
        let elem = size * count_per;
        let stride = view["byteStride"]
            .as_u64()
            .map_or(elem, |s| s as usize)
            .max(elem);
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
            + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = view["byteLength"].as_u64().unwrap_or(0) as usize;
        let end = (view["byteOffset"].as_u64().unwrap_or(0) as usize).saturating_add(length);
        if count > buffer.len() || end > buffer.len() {
            return Err(Error::new("an accessor reaches past its buffer"));
        }
        (0..count)
            .map(|i| {
                let at = start + i * stride;
                if at + elem > end {
                    return Err(Error::new("an accessor reaches past its view"));
                }
                Ok(&buffer[at..at + elem])
            })
            .collect()
    }

    fn floats(&self, index: usize, per: usize) -> Result<Vec<f64>> {
        if self.doc["accessors"][index]["componentType"].as_u64() != Some(5126) {
            return Err(Error::new("glTF positions must be 32-bit floats"));
        }
        Ok(self
            .elements(index, 4, per)?
            .into_iter()
            .flat_map(|e| {
                e.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f64::from(f32::from_le_bytes([c[0], c[1], c[2], c[3]])))
            })
            .collect())
    }

    fn indices(&self, index: usize) -> Result<Vec<u32>> {
        let size = match self.doc["accessors"][index]["componentType"].as_u64() {
            Some(5121) => 1,
            Some(5123) => 2,
            Some(5125) => 4,
            _ => return Err(Error::new("glTF indices have an unknown type")),
        };
        Ok(self
            .elements(index, size, 1)?
            .into_iter()
            .map(|e| match size {
                1 => u32::from(e[0]),
                2 => u32::from(u16::from_le_bytes([e[0], e[1]])),
                _ => u32::from_le_bytes([e[0], e[1], e[2], e[3]]),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::tetra;

    #[test]
    fn a_glb_comes_back_in_millimetres_with_z_up() {
        let bytes = write(&[tetra()]);
        assert_eq!(bytes.len() % 4, 0);
        let back = read(&bytes, &|_| None).unwrap_or_default();
        assert_eq!(back.len(), 1);
        for (a, b) in back[0].soup.points.iter().zip(&tetra().soup.points) {
            for k in 0..3 {
                assert!((a[k] - b[k]).abs() < 1e-4, "{a:?} {b:?}");
            }
        }
        assert!(back[0].soup.volume() > 0.0);
    }

    #[test]
    fn an_embedded_gltf_and_rubbish() {
        let data = base64::engine::general_purpose::STANDARD.encode(
            [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<u8>>(),
        );
        let gltf = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":36,"uri":"data:application/octet-stream;base64,{data}"}}],"bufferViews":[{{"buffer":0,"byteLength":36}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"nodes":[{{"mesh":0}}]}}"#
        );
        let back = read(gltf.as_bytes(), &|_| None).unwrap_or_default();
        assert_eq!(back[0].soup.points[1], [1000.0, 0.0, 0.0]);
        assert!(read(b"{}", &|_| None).is_err());
        assert!(read(b"glTF\x02\0\0\0", &|_| None).is_err());
        let bad = gltf.replace("\"count\":3", "\"count\":30000");
        assert!(read(bad.as_bytes(), &|_| None).is_err());
    }
}
