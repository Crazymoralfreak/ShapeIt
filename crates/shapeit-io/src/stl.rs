//! STL, text and binary. Read: every facet; the points are not shared yet
//! (repair welds them). Written binary, in millimetres.

use shapeit_mesh::Soup;

use crate::{Error, MAX_TRIANGLES, Named, Result};

/// Whether the bytes are binary STL: the triangle count fits the length.
/// Some binary files start with "solid" too, so the length decides.
fn is_binary(bytes: &[u8]) -> bool {
    if bytes.len() < 84 {
        return false;
    }
    let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    84usize.saturating_add(n.saturating_mul(50)) == bytes.len()
        || !bytes[..bytes.len().min(512)].starts_with(b"solid")
}

pub fn read(bytes: &[u8]) -> Result<Soup> {
    let soup = if is_binary(bytes) {
        read_binary(bytes)?
    } else {
        read_text(bytes)?
    };
    if soup.triangles.is_empty() {
        return Err(Error::new("the STL file has no triangles"));
    }
    Ok(soup)
}

fn read_binary(bytes: &[u8]) -> Result<Soup> {
    if bytes.len() < 84 {
        return Err(Error::new("too short for binary STL"));
    }
    let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    let available = (bytes.len() - 84) / 50;
    if n > available {
        return Err(Error::new(format!(
            "the file says {n} triangles but holds {available}"
        )));
    }
    if n > MAX_TRIANGLES {
        return Err(Error::too_large(n));
    }
    let f = |o: usize| {
        f64::from(f32::from_le_bytes([
            bytes[o],
            bytes[o + 1],
            bytes[o + 2],
            bytes[o + 3],
        ]))
    };
    let mut soup = Soup {
        points: Vec::with_capacity(n * 3),
        triangles: Vec::with_capacity(n),
    };
    for i in 0..n {
        let base = 84 + i * 50 + 12;
        let first = soup.points.len() as u32;
        for k in 0..3 {
            let o = base + k * 12;
            soup.points.push([f(o), f(o + 4), f(o + 8)]);
        }
        soup.triangles.push([first, first + 1, first + 2]);
    }
    Ok(soup)
}

fn read_text(bytes: &[u8]) -> Result<Soup> {
    let text = String::from_utf8_lossy(bytes);
    let mut soup = Soup::default();
    let mut corners: Vec<[f64; 3]> = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("vertex") => {
                let v: Vec<f64> = words.filter_map(|w| w.parse().ok()).collect();
                let [x, y, z] = v[..] else {
                    return Err(Error::new(format!(
                        "line {}: a vertex needs x y z",
                        line_no + 1
                    )));
                };
                corners.push([x, y, z]);
            }
            Some("endloop") => {
                // A facet with more than three corners is a fan.
                if corners.len() >= 3 {
                    let first = soup.points.len() as u32;
                    soup.points.extend(corners.iter().copied());
                    for k in 1..corners.len() as u32 - 1 {
                        soup.triangles.push([first, first + k, first + k + 1]);
                    }
                }
                corners.clear();
                if soup.triangles.len() > MAX_TRIANGLES {
                    return Err(Error::too_large(soup.triangles.len()));
                }
            }
            _ => {}
        }
    }
    Ok(soup)
}

/// Binary STL of all parts together.
pub fn write(parts: &[Named]) -> Vec<u8> {
    let count: usize = parts.iter().map(|p| p.soup.triangles.len()).sum();
    let mut out = Vec::with_capacity(84 + count * 50);
    let mut header = [0u8; 80];
    let title = b"ShapeIt binary STL, millimetres";
    header[..title.len()].copy_from_slice(title);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(count.min(u32::MAX as usize) as u32).to_le_bytes());
    for part in parts {
        for &t in &part.soup.triangles {
            let [a, b, c] = part.soup.corners(t);
            let n = shapeit_mesh::linalg::unit(part.soup.normal(t));
            for v in [n, a, b, c] {
                for x in v {
                    out.extend_from_slice(&(x as f32).to_le_bytes());
                }
            }
            out.extend_from_slice(&[0, 0]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::tetra;

    #[test]
    fn binary_and_text_read_the_same() {
        let bytes = write(&[tetra()]);
        let soup = read(&bytes).unwrap_or_default();
        assert_eq!(soup.triangles.len(), 4);
        let text = "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n";
        let soup = read(text.as_bytes()).unwrap_or_default();
        assert_eq!(soup.points[1], [1.0, 0.0, 0.0]);
        assert_eq!(soup.triangles.len(), 1);
    }

    #[test]
    fn a_lying_count_is_refused() {
        let mut bytes = write(&[tetra()]);
        bytes[80] = 200;
        bytes[0] = b'x';
        assert!(read(&bytes).is_err());
        assert!(read(b"").is_err());
    }
}
