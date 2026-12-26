//! USDZ for AR Quick Look on iPhone and iPad (plan Д-38): a scene in the
//! text form of USD inside an uncompressed zip whose files start on 64-byte
//! boundaries, as the format requires. The model is in millimetres with
//! `metersPerUnit = 0.001`, so AR shows it at its real size, Y up.

use std::fmt::Write as _;

use crate::ShownBody;

fn linear(c: u8) -> f64 {
    let v = f64::from(c) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// A USD prim name from a person's name: letters, digits and `_`, not
/// starting with a digit, unique among `taken`.
fn prim_name(name: &str, taken: &mut std::collections::BTreeSet<String>) -> String {
    let mut out: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "Body_");
    }
    let mut unique = out.clone();
    let mut k = 2;
    while !taken.insert(unique.clone()) {
        unique = format!("{out}_{k}");
        k += 1;
    }
    unique
}

/// Z up to Y up.
fn y_up(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

fn tuples(points: impl Iterator<Item = [f32; 3]>) -> String {
    let mut s = String::new();
    for (i, p) in points.enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "({}, {}, {})", p[0], p[1], p[2]);
    }
    s
}

/// The scene of `bodies` as USDA text.
pub fn usda(bodies: &[ShownBody]) -> String {
    let mut s = String::new();
    s.push_str(
        "#usda 1.0\n(\n    defaultPrim = \"Model\"\n    metersPerUnit = 0.001\n    upAxis = \"Y\"\n    doc = \"ShapeIt\"\n)\n\n",
    );
    s.push_str("def Xform \"Model\" (\n    kind = \"component\"\n)\n{\n");
    s.push_str("    def Scope \"Materials\"\n    {\n");
    for (k, body) in bodies.iter().enumerate() {
        let look = &body.look;
        let [r, g, b] = look.colour;
        let _ = write!(
            s,
            "        def Material \"M{k}\"\n        {{\n            token outputs:surface.connect = </Model/Materials/M{k}/Surface.outputs:surface>\n\n            def Shader \"Surface\"\n            {{\n                uniform token info:id = \"UsdPreviewSurface\"\n                color3f inputs:diffuseColor = ({:.4}, {:.4}, {:.4})\n                float inputs:metallic = {:.3}\n                float inputs:roughness = {:.3}\n                float inputs:opacity = {:.3}\n                token outputs:surface\n            }}\n        }}\n",
            linear(r),
            linear(g),
            linear(b),
            look.metallic,
            look.roughness,
            look.opacity,
        );
    }
    s.push_str("    }\n");
    let mut taken = std::collections::BTreeSet::new();
    for (k, body) in bodies.iter().enumerate() {
        let mesh = &body.mesh;
        let name = prim_name(&body.name, &mut taken);
        let points: Vec<[f32; 3]> = mesh.positions.iter().map(|&p| y_up(p)).collect();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in &points {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        if points.is_empty() {
            lo = [0.0; 3];
            hi = [0.0; 3];
        }
        let counts = vec!["3"; mesh.indices.len() / 3].join(", ");
        let indices: Vec<String> = mesh.indices.iter().map(u32::to_string).collect();
        let _ = write!(
            s,
            "\n    def Mesh \"{name}\" (\n        prepend apiSchemas = [\"MaterialBindingAPI\"]\n    )\n    {{\n        float3[] extent = [{}]\n        int[] faceVertexCounts = [{counts}]\n        int[] faceVertexIndices = [{}]\n        point3f[] points = [{}]\n        normal3f[] normals = [{}] (\n            interpolation = \"vertex\"\n        )\n        uniform token subdivisionScheme = \"none\"\n        rel material:binding = </Model/Materials/M{k}>\n    }}\n",
            tuples([lo, hi].into_iter()),
            indices.join(", "),
            tuples(points.into_iter()),
            tuples(mesh.normals.iter().map(|&n| y_up(n))),
        );
    }
    s.push_str("}\n");
    s
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *entry = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

/// An uncompressed zip of `files` whose data start on 64-byte boundaries.
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len();
        let crc = crc32(data);
        // Padding in an extra field puts the data on a 64-byte boundary.
        let base = offset + 30 + name.len();
        let mut pad = (64 - (base + 4) % 64) % 64;
        let extra_len = 4 + pad;
        let mut local = Vec::new();
        local.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes()); // version
        local.extend_from_slice(&0u16.to_le_bytes()); // flags
        local.extend_from_slice(&0u16.to_le_bytes()); // stored
        local.extend_from_slice(&0u16.to_le_bytes()); // time
        local.extend_from_slice(&0x21u16.to_le_bytes()); // date: 1980-01-01
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name.len() as u16).to_le_bytes());
        local.extend_from_slice(&(extra_len as u16).to_le_bytes());
        local.extend_from_slice(name.as_bytes());
        local.extend_from_slice(&0x1986u16.to_le_bytes());
        local.extend_from_slice(&(pad as u16).to_le_bytes());
        while pad > 0 {
            local.push(0);
            pad -= 1;
        }
        out.extend_from_slice(&local);
        out.extend_from_slice(data);
        let mut entry = Vec::new();
        entry.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        entry.extend_from_slice(&20u16.to_le_bytes());
        entry.extend_from_slice(&20u16.to_le_bytes());
        entry.extend_from_slice(&0u16.to_le_bytes());
        entry.extend_from_slice(&0u16.to_le_bytes());
        entry.extend_from_slice(&0u16.to_le_bytes());
        entry.extend_from_slice(&0x21u16.to_le_bytes());
        entry.extend_from_slice(&crc.to_le_bytes());
        entry.extend_from_slice(&(data.len() as u32).to_le_bytes());
        entry.extend_from_slice(&(data.len() as u32).to_le_bytes());
        entry.extend_from_slice(&(name.len() as u16).to_le_bytes());
        entry.extend_from_slice(&0u16.to_le_bytes()); // extra
        entry.extend_from_slice(&0u16.to_le_bytes()); // comment
        entry.extend_from_slice(&0u16.to_le_bytes()); // disk
        entry.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        entry.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        entry.extend_from_slice(&(offset as u32).to_le_bytes());
        entry.extend_from_slice(name.as_bytes());
        central.extend(entry);
    }
    let central_at = out.len();
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&(central_at as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// `bodies` as a `.usdz` file.
pub fn write(bodies: &[ShownBody]) -> Vec<u8> {
    let scene = usda(bodies);
    zip(&[("model.usda", scene.as_bytes())])
}

/// The files of a `.usdz` with where their data start, after checking it
/// is what AR Quick Look reads: stored, aligned, the first file a USD
/// layer, and every checksum right.
pub fn check(bytes: &[u8]) -> Result<Vec<(String, usize, usize)>, String> {
    let u16_at = |o: usize| {
        bytes
            .get(o..o + 2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]) as usize)
            .ok_or_else(|| "the file is cut short".to_string())
    };
    let u32_at = |o: usize| {
        bytes
            .get(o..o + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
            .ok_or_else(|| "the file is cut short".to_string())
    };
    let mut files = Vec::new();
    let mut at = 0;
    while u32_at(at)? == 0x0403_4B50 {
        if u16_at(at + 8)? != 0 {
            return Err("a file in the archive is compressed".into());
        }
        let crc = u32_at(at + 14)?;
        let len = u32_at(at + 18)? as usize;
        let name_len = u16_at(at + 26)?;
        let extra_len = u16_at(at + 28)?;
        let name = String::from_utf8_lossy(
            bytes
                .get(at + 30..at + 30 + name_len)
                .ok_or("the file is cut short")?,
        )
        .to_string();
        let data_at = at + 30 + name_len + extra_len;
        if data_at % 64 != 0 {
            return Err(format!("{name} does not start on a 64-byte boundary"));
        }
        let data = bytes
            .get(data_at..data_at + len)
            .ok_or("the file is cut short")?;
        if crc32(data) != crc {
            return Err(format!("{name} has a wrong checksum"));
        }
        files.push((name, data_at, len));
        at = data_at + len;
    }
    let first = files.first().ok_or("the archive is empty")?;
    if !(first.0.ends_with(".usda") || first.0.ends_with(".usdc")) {
        return Err("the first file is not a USD layer".into());
    }
    let text = &bytes[first.1..first.1 + first.2];
    if first.0.ends_with(".usda") && !text.starts_with(b"#usda 1.0") {
        return Err("the layer does not start with #usda 1.0".into());
    }
    Ok(files)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_standard() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn names_are_usd_identifiers() {
        let mut taken = Default::default();
        assert_eq!(prim_name("Кронштейн 1", &mut taken), "__________1");
        assert_eq!(prim_name("2nd", &mut taken), "Body_2nd");
        assert_eq!(prim_name("2nd", &mut taken), "Body_2nd_2");
    }

    #[test]
    fn the_archive_is_aligned() {
        let a = vec![7u8; 100];
        let file = zip(&[("model.usda", b"#usda 1.0\n"), ("tex.png", &a)]);
        let files = check(&file).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.1 % 64 == 0));
    }
}
