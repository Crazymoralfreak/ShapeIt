//! Wavefront OBJ: points (`v`) and faces (`f`), split into parts by `o` and
//! `g`. Polygons become fans; negative indices count from the end.

use shapeit_mesh::Soup;

use crate::{Error, MAX_TRIANGLES, Named, Result};

pub fn read(bytes: &[u8]) -> Result<Vec<Named>> {
    let text = String::from_utf8_lossy(bytes);
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut parts: Vec<(String, Vec<[u32; 3]>)> = vec![(String::new(), Vec::new())];
    let mut total = 0usize;
    for (line_no, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("");
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => {
                let v: Vec<f64> = words.take(3).filter_map(|w| w.parse().ok()).collect();
                let [x, y, z] = v[..] else {
                    return Err(Error::new(format!(
                        "line {}: a point needs x y z",
                        line_no + 1
                    )));
                };
                points.push([x, y, z]);
            }
            Some("o" | "g") => {
                let name = words.collect::<Vec<_>>().join(" ");
                if parts.last().is_some_and(|p| p.1.is_empty()) {
                    if let Some(last) = parts.last_mut() {
                        last.0 = name;
                    }
                } else {
                    parts.push((name, Vec::new()));
                }
            }
            Some("f") => {
                let mut ids = Vec::new();
                for w in words {
                    let first = w.split('/').next().unwrap_or("");
                    let i: i64 = first.parse().map_err(|_| {
                        Error::new(format!("line {}: «{w}» is not a point number", line_no + 1))
                    })?;
                    let n = points.len() as i64;
                    let index = if i < 0 { n + i } else { i - 1 };
                    if !(0..n).contains(&index) {
                        return Err(Error::new(format!(
                            "line {}: point {i} does not exist",
                            line_no + 1
                        )));
                    }
                    ids.push(index as u32);
                }
                if ids.len() >= 3 {
                    if let Some(part) = parts.last_mut() {
                        for k in 1..ids.len() - 1 {
                            part.1.push([ids[0], ids[k], ids[k + 1]]);
                        }
                    }
                    total += ids.len() - 2;
                    if total > MAX_TRIANGLES {
                        return Err(Error::too_large(total));
                    }
                }
            }
            _ => {}
        }
    }
    let named: Vec<Named> = parts
        .into_iter()
        .filter(|p| !p.1.is_empty())
        .enumerate()
        .map(|(i, (name, triangles))| {
            let mut soup = Soup {
                points: points.clone(),
                triangles,
            };
            soup.compact();
            Named {
                name: if name.is_empty() {
                    format!("Part {}", i + 1)
                } else {
                    name
                },
                soup,
            }
        })
        .collect();
    if named.is_empty() {
        return Err(Error::new("the OBJ file has no faces"));
    }
    Ok(named)
}

pub fn write(parts: &[Named]) -> Vec<u8> {
    let mut out = String::from("# ShapeIt, millimetres\n");
    let mut base = 1u64;
    for part in parts {
        out.push_str(&format!("o {}\n", part.name.replace(['\n', '\r'], " ")));
        for p in &part.soup.points {
            out.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
        }
        for t in &part.soup.triangles {
            out.push_str(&format!(
                "f {} {} {}\n",
                u64::from(t[0]) + base,
                u64::from(t[1]) + base,
                u64::from(t[2]) + base
            ));
        }
        base += part.soup.points.len() as u64;
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::tetra;

    #[test]
    fn parts_survive_a_round_trip() {
        let mut second = tetra();
        second.name = "Second".into();
        let bytes = write(&[tetra(), second]);
        let back = read(&bytes).unwrap_or_default();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].name, "Second");
        let mut got = back[1].soup.points.clone();
        let mut want = tetra().soup.points;
        got.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        want.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        assert_eq!(got, want);
        assert!((back[1].soup.volume().abs() - tetra().soup.volume().abs()).abs() < 1e-9);
    }

    #[test]
    fn quads_negative_indices_and_bad_numbers() {
        let back =
            read(b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf -4 -3/1 -2//3 -1\n").unwrap_or_default();
        assert_eq!(back[0].soup.triangles.len(), 2);
        assert!(read(b"v 0 0 0\nf 1 2 3\n").is_err());
        assert!(read(b"v 0 0\n").is_err());
    }
}
