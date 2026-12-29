//! E57 point clouds (ASTM E2807), read only: the Cartesian or spherical
//! points of every scan, moved by its pose, in millimetres. Colours,
//! intensities and images are not read. The page checksums are not
//! checked: a damaged page gives wrong points, not a crash.

use crate::{Error, MAX_POINTS, Result};
use shapeit_mesh::Cloud;

const PAGE: usize = 1024;
const DATA: usize = 1020;

/// The file without its page checksums: offsets in the XML are physical,
/// [`logical`] turns them into places in this.
fn strip(bytes: &[u8]) -> Vec<u8> {
    bytes
        .chunks(PAGE)
        .flat_map(|page| &page[..page.len().min(DATA)])
        .copied()
        .collect()
}

fn logical(physical: u64) -> usize {
    let p = physical as usize;
    p / PAGE * DATA + (p % PAGE).min(DATA)
}

fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    let s = b.get(o..o + 8)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}
fn u16_at(b: &[u8], o: usize) -> Option<usize> {
    let s = b.get(o..o + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]) as usize)
}

/// How a field of a point is stored.
#[derive(Clone, Debug)]
enum Field {
    Float {
        bits: usize,
    },
    Integer {
        bits: usize,
        min: i64,
        scale: f64,
        offset: f64,
    },
}

impl Field {
    fn of(n: &roxmltree::Node) -> Result<Field> {
        let num = |a: &str, d: f64| {
            n.attribute(a)
                .and_then(|v| v.trim().parse::<f64>().ok())
                .unwrap_or(d)
        };
        match n.attribute("type") {
            Some("Float") => Ok(Field::Float {
                bits: if n.attribute("precision") == Some("single") {
                    32
                } else {
                    64
                },
            }),
            Some(t @ ("Integer" | "ScaledInteger")) => {
                let min = n
                    .attribute("minimum")
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                let max = n
                    .attribute("maximum")
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                if max < min {
                    return Err(Error::new("an E57 field's maximum is below its minimum"));
                }
                let range = (max as i128 - min as i128 + 1) as u128;
                let bits = (128 - (range - 1).leading_zeros()) as usize;
                let (scale, offset) = if t == "ScaledInteger" {
                    (num("scale", 1.0), num("offset", 0.0))
                } else {
                    (1.0, 0.0)
                };
                Ok(Field::Integer {
                    bits: bits.min(64),
                    min,
                    scale,
                    offset,
                })
            }
            other => Err(Error::new(format!(
                "E57 fields of type {other:?} are not read"
            ))),
        }
    }

    fn bits(&self) -> usize {
        match self {
            Field::Float { bits } | Field::Integer { bits, .. } => *bits,
        }
    }

    /// Value `i` of the stream.
    fn value(&self, stream: &[u8], i: usize) -> Option<f64> {
        let bits = self.bits();
        let raw = if bits == 0 {
            0
        } else {
            read_bits(stream, i * bits, bits)?
        };
        Some(match self {
            Field::Float { bits: 32 } => f64::from(f32::from_bits(raw as u32)),
            Field::Float { .. } => f64::from_bits(raw),
            Field::Integer {
                min, scale, offset, ..
            } => ((*min as i128 + raw as i128) as f64) * scale + offset,
        })
    }
}

/// `n` bits starting at bit `at`, least significant first.
fn read_bits(b: &[u8], at: usize, n: usize) -> Option<u64> {
    let mut v: u64 = 0;
    for k in 0..n {
        let bit = at + k;
        let byte = *b.get(bit / 8)?;
        if byte >> (bit % 8) & 1 == 1 {
            v |= 1 << k;
        }
    }
    Some(v)
}

/// The bytes of each stream of a compressed vector.
fn streams(data: &[u8], section: u64, count: usize) -> Result<Vec<Vec<u8>>> {
    let at = logical(section);
    let length =
        u64_at(data, at + 8).ok_or_else(|| Error::new("an E57 section is cut off"))? as usize;
    let first =
        logical(u64_at(data, at + 16).ok_or_else(|| Error::new("an E57 section is cut off"))?);
    let end = at.saturating_add(length).min(data.len());
    let mut out: Vec<Vec<u8>> = vec![Vec::new(); count];
    let mut p = first;
    while p + 6 <= end {
        let kind = data[p];
        let len = u16_at(data, p + 2).ok_or_else(|| Error::new("an E57 packet is cut off"))? + 1;
        if kind == 1 {
            let n = u16_at(data, p + 4).ok_or_else(|| Error::new("an E57 packet is cut off"))?;
            if n != count {
                return Err(Error::new("an E57 packet has the wrong number of streams"));
            }
            let mut q = p + 6 + 2 * n;
            for (s, stream) in out.iter_mut().enumerate() {
                let l = u16_at(data, p + 6 + 2 * s)
                    .ok_or_else(|| Error::new("an E57 packet is cut off"))?;
                let bytes = data
                    .get(q..q + l)
                    .ok_or_else(|| Error::new("an E57 packet is cut off"))?;
                stream.extend_from_slice(bytes);
                q += l;
            }
        } else if kind != 0 && kind != 2 {
            break;
        }
        p += len;
    }
    Ok(out)
}

fn text_of(n: Option<roxmltree::Node>) -> f64 {
    n.and_then(|n| n.text())
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0.0)
}

fn child<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<roxmltree::Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

pub fn read(bytes: &[u8]) -> Result<Cloud> {
    if bytes.len() < 48 || &bytes[..8] != b"ASTM-E57" {
        return Err(Error::new("not an E57 file"));
    }
    let data = strip(bytes);
    let xml_at = logical(u64_at(bytes, 24).unwrap_or(0));
    let xml_len = u64_at(bytes, 32).unwrap_or(0) as usize;
    let xml = data
        .get(xml_at..xml_at.saturating_add(xml_len))
        .ok_or_else(|| Error::new("the E57 description is cut off"))?;
    let xml =
        std::str::from_utf8(xml).map_err(|_| Error::new("the E57 description is not UTF-8"))?;
    let doc = roxmltree::Document::parse(xml)
        .map_err(|e| Error::new(format!("bad E57 description: {e}")))?;
    let mut cloud = Cloud::default();
    let data3d = doc
        .descendants()
        .find(|n| n.has_tag_name("data3D"))
        .ok_or_else(|| Error::new("the E57 has no scans"))?;
    for scan in data3d.children().filter(|c| c.is_element()) {
        let Some(points) = child(scan, "points") else {
            continue;
        };
        let count: usize = points
            .attribute("recordCount")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if cloud.points.len().saturating_add(count) > MAX_POINTS {
            return Err(Error::new("the scan has too many points"));
        }
        let offset: u64 = points
            .attribute("fileOffset")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| Error::new("an E57 scan has no data"))?;
        let proto =
            child(points, "prototype").ok_or_else(|| Error::new("an E57 scan has no prototype"))?;
        let fields: Vec<(String, Field)> = proto
            .children()
            .filter(|c| c.is_element())
            .map(|c| Field::of(&c).map(|f| (c.tag_name().name().to_owned(), f)))
            .collect::<Result<_>>()?;
        let raw = streams(&data, offset, fields.len())?;
        let find = |name: &str| fields.iter().position(|f| f.0 == name);
        let get = |i: Option<usize>, k: usize| -> Option<f64> {
            let i = i?;
            fields[i].1.value(&raw[i], k)
        };
        let (cx, cy, cz) = (find("cartesianX"), find("cartesianY"), find("cartesianZ"));
        let (sr, sa, se) = (
            find("sphericalRange"),
            find("sphericalAzimuth"),
            find("sphericalElevation"),
        );
        let invalid = find("cartesianInvalidState").or_else(|| find("sphericalInvalidState"));
        let cartesian = cx.is_some() && cy.is_some() && cz.is_some();
        if !cartesian && (sr.is_none() || sa.is_none() || se.is_none()) {
            return Err(Error::new(
                "an E57 scan has neither Cartesian nor spherical points",
            ));
        }
        // The scan's pose: rotation (quaternion) then translation.
        let pose = child(scan, "pose");
        let rot = pose.and_then(|p| child(p, "rotation"));
        let tr = pose.and_then(|p| child(p, "translation"));
        let (w, x, y, z) = match rot {
            Some(r) => (
                text_of(child(r, "w")),
                text_of(child(r, "x")),
                text_of(child(r, "y")),
                text_of(child(r, "z")),
            ),
            None => (1.0, 0.0, 0.0, 0.0),
        };
        let t = tr.map_or([0.0; 3], |t| {
            [
                text_of(child(t, "x")),
                text_of(child(t, "y")),
                text_of(child(t, "z")),
            ]
        });
        let m = [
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
        for k in 0..count {
            if get(invalid, k).is_some_and(|v| v != 0.0) {
                continue;
            }
            let p = if cartesian {
                match (get(cx, k), get(cy, k), get(cz, k)) {
                    (Some(a), Some(b), Some(c)) => [a, b, c],
                    _ => return Err(Error::new("an E57 scan holds fewer points than it says")),
                }
            } else {
                match (get(sr, k), get(sa, k), get(se, k)) {
                    (Some(r), Some(a), Some(e)) => {
                        [r * e.cos() * a.cos(), r * e.cos() * a.sin(), r * e.sin()]
                    }
                    _ => return Err(Error::new("an E57 scan holds fewer points than it says")),
                }
            };
            let q: [f64; 3] =
                std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + t[r]);
            // Metres to millimetres.
            cloud.points.push(q.map(|v| v * 1000.0));
        }
    }
    if cloud.points.is_empty() {
        return Err(Error::new("the E57 has no points"));
    }
    Ok(cloud)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An E57 file of `points` in metres: doubles for x, y and a scaled
    /// integer of 0.1 mm for z, with a pose moving it by 1 m along x.
    pub fn sample(points: &[[f64; 3]]) -> Vec<u8> {
        // The packet: three streams.
        let xs: Vec<u8> = points.iter().flat_map(|p| p[0].to_le_bytes()).collect();
        let ys: Vec<u8> = points.iter().flat_map(|p| p[1].to_le_bytes()).collect();
        // z as an integer of 0.1 mm from −10 m to 10 m: 18 bits.
        let mut zs = vec![0u8; (points.len() * 18).div_ceil(8)];
        for (i, p) in points.iter().enumerate() {
            let raw = ((p[2] / 0.0001).round() as i64 + 100_000) as u64;
            for k in 0..18 {
                if raw >> k & 1 == 1 {
                    let bit = i * 18 + k;
                    zs[bit / 8] |= 1 << (bit % 8);
                }
            }
        }
        let mut packet = vec![1u8, 0, 0, 0, 3, 0];
        for s in [&xs, &ys, &zs] {
            packet.extend_from_slice(&(s.len() as u16).to_le_bytes());
        }
        for s in [&xs, &ys, &zs] {
            packet.extend_from_slice(s);
        }
        while packet.len() % 4 != 0 {
            packet.push(0);
        }
        let len = (packet.len() - 1) as u16;
        packet[2..4].copy_from_slice(&len.to_le_bytes());
        // Logical layout: header 48, section header 32 at 48, packet at 80,
        // then the XML.
        let section_at = 48usize;
        let packet_at = 80usize;
        let xml_at = packet_at + packet.len();
        let physical = |l: usize| (l / DATA * PAGE + l % DATA) as u64;
        let xml = format!(
            r#"<?xml version="1.0"?><e57Root type="Structure"><data3D type="Vector"><vectorChild type="Structure">
<pose type="Structure"><rotation type="Structure"><w type="Float">1</w><x type="Float">0</x><y type="Float">0</y><z type="Float">0</z></rotation>
<translation type="Structure"><x type="Float">1</x><y type="Float">0</y><z type="Float">0</z></translation></pose>
<points type="CompressedVector" fileOffset="{}" recordCount="{}"><prototype type="Structure">
<cartesianX type="Float"/><cartesianY type="Float" precision="double"/><cartesianZ type="ScaledInteger" minimum="-100000" maximum="100000" scale="0.0001"/>
</prototype><codecs type="Vector"/></points></vectorChild></data3D></e57Root>"#,
            physical(section_at),
            points.len()
        );
        let mut logical_bytes = vec![0u8; 48];
        logical_bytes[..8].copy_from_slice(b"ASTM-E57");
        logical_bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
        logical_bytes[24..32].copy_from_slice(&physical(xml_at).to_le_bytes());
        logical_bytes[32..40].copy_from_slice(&(xml.len() as u64).to_le_bytes());
        logical_bytes[40..48].copy_from_slice(&(PAGE as u64).to_le_bytes());
        let mut section = vec![1u8, 0, 0, 0, 0, 0, 0, 0];
        section.extend_from_slice(&((32 + packet.len()) as u64).to_le_bytes());
        section.extend_from_slice(&physical(packet_at).to_le_bytes());
        section.extend_from_slice(&0u64.to_le_bytes());
        logical_bytes.extend_from_slice(&section);
        logical_bytes.extend_from_slice(&packet);
        logical_bytes.extend_from_slice(xml.as_bytes());
        // Into pages with (unchecked) checksums.
        let mut out = Vec::new();
        for chunk in logical_bytes.chunks(DATA) {
            out.extend_from_slice(chunk);
            out.resize(out.len() + DATA - chunk.len(), 0);
            out.extend_from_slice(&[0, 0, 0, 0]);
        }
        out
    }

    #[test]
    fn points_come_back_moved_and_in_millimetres() {
        let pts: Vec<[f64; 3]> = (0..300)
            .map(|i| {
                let a = f64::from(i) * 0.1;
                [0.5 * a.cos(), 0.5 * a.sin(), f64::from(i) * 0.001]
            })
            .collect();
        let cloud = read(&sample(&pts)).unwrap_or_default();
        assert_eq!(cloud.points.len(), 300);
        for (got, want) in cloud.points.iter().zip(&pts) {
            assert!((got[0] - (want[0] + 1.0) * 1000.0).abs() < 1e-6);
            assert!((got[1] - want[1] * 1000.0).abs() < 1e-6);
            assert!((got[2] - want[2] * 1000.0).abs() < 0.11, "{got:?} {want:?}");
        }
    }

    #[test]
    fn rubbish_is_refused() {
        assert!(read(b"ASTM-E57").is_err());
        let mut bad = sample(&[[0.0; 3]; 10]);
        bad.truncate(200);
        assert!(read(&bad).is_err());
    }
}
