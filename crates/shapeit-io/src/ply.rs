//! PLY (Stanford): text and binary, either byte order. A file with faces is
//! a mesh; one with only points is a point cloud (scans, Д-37).

use shapeit_mesh::{Cloud, Soup};

use crate::{Error, MAX_POINTS, MAX_TRIANGLES, Result, Scan};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ty {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Ty {
    fn parse(s: &str) -> Option<Ty> {
        Some(match s {
            "char" | "int8" => Ty::I8,
            "uchar" | "uint8" => Ty::U8,
            "short" | "int16" => Ty::I16,
            "ushort" | "uint16" => Ty::U16,
            "int" | "int32" => Ty::I32,
            "uint" | "uint32" => Ty::U32,
            "float" | "float32" => Ty::F32,
            "double" | "float64" => Ty::F64,
            _ => return None,
        })
    }
    fn size(self) -> usize {
        match self {
            Ty::I8 | Ty::U8 => 1,
            Ty::I16 | Ty::U16 => 2,
            Ty::I32 | Ty::U32 | Ty::F32 => 4,
            Ty::F64 => 8,
        }
    }
}

#[derive(Debug)]
enum Property {
    Scalar(String, Ty),
    List(String, Ty, Ty),
}

#[derive(Debug)]
struct Element {
    name: String,
    count: usize,
    properties: Vec<Property>,
}

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Text,
    Little,
    Big,
}

/// Reads values one after another, from text or binary.
struct Reader<'a> {
    format: Format,
    bytes: &'a [u8],
    at: usize,
    words: std::str::SplitAsciiWhitespace<'a>,
}

impl Reader<'_> {
    fn value(&mut self, ty: Ty) -> Result<f64> {
        if self.format == Format::Text {
            return self
                .words
                .next()
                .and_then(|w| w.parse::<f64>().ok())
                .ok_or_else(|| Error::new("the PLY data ends early or has a bad number"));
        }
        let n = ty.size();
        let Some(raw) = self.bytes.get(self.at..self.at + n) else {
            return Err(Error::new("the PLY data ends early"));
        };
        self.at += n;
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(raw);
        if self.format == Format::Big {
            b[..n].reverse();
        }
        Ok(match ty {
            Ty::I8 => f64::from(b[0] as i8),
            Ty::U8 => f64::from(b[0]),
            Ty::I16 => f64::from(i16::from_le_bytes([b[0], b[1]])),
            Ty::U16 => f64::from(u16::from_le_bytes([b[0], b[1]])),
            Ty::I32 => f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Ty::U32 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Ty::F32 => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Ty::F64 => f64::from_le_bytes(b),
        })
    }
}

pub fn read(bytes: &[u8]) -> Result<Scan> {
    let end = bytes
        .windows(10)
        .position(|w| w == b"end_header")
        .ok_or_else(|| Error::new("not a PLY file: no end_header"))?;
    let header = String::from_utf8_lossy(&bytes[..end]);
    let mut lines = header.lines();
    if lines.next().map(str::trim) != Some("ply") {
        return Err(Error::new("not a PLY file"));
    }
    let mut format = None;
    let mut elements: Vec<Element> = Vec::new();
    for line in lines {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => {
                format = Some(match *f {
                    "ascii" => Format::Text,
                    "binary_little_endian" => Format::Little,
                    "binary_big_endian" => Format::Big,
                    other => return Err(Error::new(format!("PLY format {other} is unknown"))),
                });
            }
            ["element", name, count] => elements.push(Element {
                name: (*name).to_owned(),
                count: count
                    .parse()
                    .map_err(|_| Error::new(format!("bad count of {name}")))?,
                properties: Vec::new(),
            }),
            ["property", "list", count, item, name] => {
                let (Some(c), Some(i)) = (Ty::parse(count), Ty::parse(item)) else {
                    return Err(Error::new(format!("unknown types in list {name}")));
                };
                if let Some(e) = elements.last_mut() {
                    e.properties.push(Property::List((*name).to_owned(), c, i));
                }
            }
            ["property", ty, name] => {
                let t = Ty::parse(ty).ok_or_else(|| Error::new(format!("unknown type {ty}")))?;
                if let Some(e) = elements.last_mut() {
                    e.properties.push(Property::Scalar((*name).to_owned(), t));
                }
            }
            _ => {}
        }
    }
    let format = format.ok_or_else(|| Error::new("the PLY header has no format"))?;
    // The data starts after the line of end_header.
    let mut start = end + 10;
    while start < bytes.len() && bytes[start] != b'\n' {
        start += 1;
    }
    start = (start + 1).min(bytes.len());
    let text = if format == Format::Text {
        std::str::from_utf8(&bytes[start..]).map_err(|_| Error::new("the PLY text is not UTF-8"))?
    } else {
        ""
    };
    let mut r = Reader {
        format,
        bytes,
        at: start,
        words: text.split_ascii_whitespace(),
    };
    let mut points = Vec::new();
    let mut normals = Vec::new();
    let mut triangles = Vec::new();
    for e in &elements {
        let is_vertex = e.name == "vertex";
        let is_face = e.name == "face";
        if is_vertex && e.count > MAX_POINTS {
            return Err(Error::too_large(e.count));
        }
        // Binary data cannot hold more items than bytes.
        if format != Format::Text && e.count > bytes.len() {
            return Err(Error::new(
                "the PLY header counts more items than the file holds",
            ));
        }
        let names: Vec<&str> = e
            .properties
            .iter()
            .map(|p| match p {
                Property::Scalar(n, _) | Property::List(n, _, _) => n.as_str(),
            })
            .collect();
        let has_normals = ["nx", "ny", "nz"].iter().all(|n| names.contains(n));
        for _ in 0..e.count {
            let mut xyz = [0.0; 3];
            let mut n = [0.0; 3];
            for p in &e.properties {
                match p {
                    Property::Scalar(name, ty) => {
                        let v = r.value(*ty)?;
                        match name.as_str() {
                            "x" => xyz[0] = v,
                            "y" => xyz[1] = v,
                            "z" => xyz[2] = v,
                            "nx" => n[0] = v,
                            "ny" => n[1] = v,
                            "nz" => n[2] = v,
                            _ => {}
                        }
                    }
                    Property::List(name, count_ty, item_ty) => {
                        let count = r.value(*count_ty)?;
                        if !(0.0..=1000.0).contains(&count) {
                            return Err(Error::new("a PLY face has a bad number of corners"));
                        }
                        let mut ids = Vec::with_capacity(count as usize);
                        for _ in 0..count as usize {
                            ids.push(r.value(*item_ty)?);
                        }
                        if is_face && (name == "vertex_indices" || name == "vertex_index") {
                            for k in 1..ids.len().saturating_sub(1) {
                                triangles.push([ids[0], ids[k], ids[k + 1]]);
                            }
                            if triangles.len() > MAX_TRIANGLES {
                                return Err(Error::too_large(triangles.len()));
                            }
                        }
                    }
                }
            }
            if is_vertex {
                points.push(xyz);
                if has_normals {
                    normals.push(n);
                }
            }
        }
    }
    if points.is_empty() {
        return Err(Error::new("the PLY file has no points"));
    }
    if triangles.is_empty() {
        return Ok(Scan::Cloud(Cloud { points, normals }));
    }
    let count = points.len() as f64;
    let triangles = triangles
        .into_iter()
        .map(|t| {
            if t.iter().all(|&i| i >= 0.0 && i < count && i.fract() == 0.0) {
                Ok(t.map(|i| i as u32))
            } else {
                Err(Error::new("a PLY face names a point that does not exist"))
            }
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Scan::Mesh(Soup { points, triangles }))
}

/// Binary little-endian PLY of a mesh.
pub fn write(soup: &Soup) -> Vec<u8> {
    let header = format!(
        "ply\nformat binary_little_endian 1.0\ncomment ShapeIt, millimetres\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nelement face {}\nproperty list uchar uint vertex_indices\nend_header\n",
        soup.points.len(),
        soup.triangles.len()
    );
    let mut out = header.into_bytes();
    for p in &soup.points {
        for v in p {
            out.extend_from_slice(&(*v as f32).to_le_bytes());
        }
    }
    for t in &soup.triangles {
        out.push(3);
        for v in t {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::tetra;

    #[test]
    fn a_binary_mesh_comes_back() {
        let t = tetra().soup;
        match read(&write(&t)) {
            Ok(Scan::Mesh(s)) => assert_eq!(s, t),
            other => unreachable!("{other:?}"),
        }
    }

    #[test]
    fn a_text_cloud_with_normals() {
        let text = b"ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float nx\nproperty float ny\nproperty float nz\nproperty uchar red\nend_header\n1 2 3 0 0 1 255\n4 5 6 0 1 0 0\n";
        match read(text) {
            Ok(Scan::Cloud(c)) => {
                assert_eq!(c.points, vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]);
                assert_eq!(c.normals[1], [0.0, 1.0, 0.0]);
            }
            other => unreachable!("{other:?}"),
        }
    }

    #[test]
    fn lies_and_rubbish_are_refused() {
        assert!(read(b"ply\nformat binary_little_endian 1.0\nelement vertex 999999\nproperty float x\nend_header\n").is_err());
        assert!(read(b"hello").is_err());
        assert!(read(b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n3 0 1 9\n").is_err());
    }
}
