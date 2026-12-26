//! A sheet as SVG, DXF (R12, read by every CAD) and vector PDF with layers.

use std::fmt::Write as _;

use crate::{Layer, Prim, Sheet};

pub fn svg(sheet: &Sheet) -> String {
    let (w, h) = (sheet.width, sheet.height);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"white\"/>\n"
    );
    for layer in Layer::ALL {
        let dashes: Vec<String> = layer.dashes().iter().map(ToString::to_string).collect();
        let dash = if dashes.is_empty() {
            String::new()
        } else {
            format!(" stroke-dasharray=\"{}\"", dashes.join(" "))
        };
        let _ = writeln!(
            out,
            "<g id=\"{}\" fill=\"none\" stroke=\"black\" stroke-width=\"{}\" stroke-linecap=\"round\"{dash}>",
            layer.name(),
            layer.width()
        );
        for item in sheet.items.iter().filter(|i| i.layer == layer) {
            match item.prim {
                Prim::Line { a, b } => {
                    let _ = writeln!(
                        out,
                        "<path d=\"M{:.3} {:.3}L{:.3} {:.3}\"/>",
                        a[0],
                        h - a[1],
                        b[0],
                        h - b[1]
                    );
                }
                Prim::Circle { centre, radius } => {
                    let _ = writeln!(
                        out,
                        "<circle cx=\"{:.3}\" cy=\"{:.3}\" r=\"{radius:.3}\"/>",
                        centre[0],
                        h - centre[1]
                    );
                }
            }
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

pub fn dxf(sheet: &Sheet) -> String {
    let mut out = String::new();
    let mut pair = |code: u16, value: &str| {
        let _ = writeln!(out, "{code}\n{value}");
    };
    pair(0, "SECTION");
    pair(2, "TABLES");
    pair(0, "TABLE");
    pair(2, "LTYPE");
    for layer in [Layer::Visible, Layer::Hidden, Layer::Centre] {
        let pattern = layer.dashes();
        pair(0, "LTYPE");
        pair(2, line_type(layer));
        pair(70, "0");
        pair(3, "");
        pair(72, "65");
        pair(73, &pattern.len().to_string());
        pair(40, &pattern.iter().sum::<f64>().to_string());
        for (i, length) in pattern.iter().enumerate() {
            let signed = if i % 2 == 0 { *length } else { -length };
            pair(49, &signed.to_string());
        }
    }
    pair(0, "ENDTAB");
    pair(0, "TABLE");
    pair(2, "LAYER");
    for layer in Layer::ALL {
        pair(0, "LAYER");
        pair(2, layer.name());
        pair(70, "0");
        pair(62, "7");
        pair(6, line_type(layer));
    }
    pair(0, "ENDTAB");
    pair(0, "ENDSEC");
    pair(0, "SECTION");
    pair(2, "ENTITIES");
    let n = |v: f64| format!("{v:.4}");
    for item in &sheet.items {
        match item.prim {
            Prim::Line { a, b } => {
                pair(0, "LINE");
                pair(8, item.layer.name());
                pair(10, &n(a[0]));
                pair(20, &n(a[1]));
                pair(11, &n(b[0]));
                pair(21, &n(b[1]));
            }
            Prim::Circle { centre, radius } => {
                pair(0, "CIRCLE");
                pair(8, item.layer.name());
                pair(10, &n(centre[0]));
                pair(20, &n(centre[1]));
                pair(40, &n(radius));
            }
        }
    }
    pair(0, "ENDSEC");
    pair(0, "EOF");
    out
}

fn line_type(layer: Layer) -> &'static str {
    match layer {
        Layer::Hidden => "DASHED",
        Layer::Centre => "CENTER",
        _ => "CONTINUOUS",
    }
}

/// Points per millimetre.
const PT: f64 = 72.0 / 25.4;

fn pdf_page(sheet: &Sheet) -> String {
    let mut out = String::from("1 J 1 j\n");
    for (i, layer) in Layer::ALL.into_iter().enumerate() {
        let dashes: Vec<String> = layer
            .dashes()
            .iter()
            .map(|d| format!("{:.2}", d * PT))
            .collect();
        let _ = writeln!(
            out,
            "/OC /L{i} BDC\n{:.3} w [{}] 0 d",
            layer.width() * PT,
            dashes.join(" ")
        );
        for item in sheet.items.iter().filter(|it| it.layer == layer) {
            match item.prim {
                Prim::Line { a, b } => {
                    let _ = writeln!(
                        out,
                        "{:.2} {:.2} m {:.2} {:.2} l S",
                        a[0] * PT,
                        a[1] * PT,
                        b[0] * PT,
                        b[1] * PT
                    );
                }
                Prim::Circle { centre, radius } => {
                    let (x, y, r) = (centre[0] * PT, centre[1] * PT, radius * PT);
                    // Four Bézier quarters.
                    let k = r * 0.552_284_75;
                    let _ = writeln!(
                        out,
                        "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c S",
                        x + r,
                        y,
                        x + r,
                        y + k,
                        x + k,
                        y + r,
                        x,
                        y + r,
                        x - k,
                        y + r,
                        x - r,
                        y + k,
                        x - r,
                        y,
                        x - r,
                        y - k,
                        x - k,
                        y - r,
                        x,
                        y - r,
                        x + k,
                        y - r,
                        x + r,
                        y - k,
                        x + r,
                        y,
                    );
                }
            }
        }
        out.push_str("EMC\n");
    }
    out
}

pub fn pdf(sheet: &Sheet) -> Vec<u8> {
    pdf_pages(std::slice::from_ref(sheet))
}

/// One page for each sheet.
pub fn pdf_pages(sheets: &[Sheet]) -> Vec<u8> {
    let count = Layer::ALL.len();
    // Objects: 1 catalog, 2 pages, 3.. layers, then a page and its content
    // for each sheet.
    let refs: Vec<String> = (0..count).map(|i| format!("{} 0 R", 3 + i)).collect();
    let names: Vec<String> = (0..count).map(|i| format!("/L{i} {} 0 R", 3 + i)).collect();
    let first = 3 + count;
    let kids: Vec<String> = (0..sheets.len())
        .map(|i| format!("{} 0 R", first + 2 * i))
        .collect();
    let mut objects = vec![
        format!(
            "<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [{r}] /D << /Order [{r}] >> >> >>",
            r = refs.join(" ")
        ),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            sheets.len()
        ),
    ];
    for layer in Layer::ALL {
        objects.push(format!("<< /Type /OCG /Name ({}) >>", layer.name()));
    }
    for (i, sheet) in sheets.iter().enumerate() {
        let content = pdf_page(sheet);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Contents {} 0 R /Resources << /Properties << {} >> >> >>",
            sheet.width * PT,
            sheet.height * PT,
            first + 2 * i + 1,
            names.join(" ")
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    let mut out = b"%PDF-1.5\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(tail, "{offset:010} 00000 n ");
    }
    let _ = write!(
        tail,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    out.extend_from_slice(tail.as_bytes());
    out
}
