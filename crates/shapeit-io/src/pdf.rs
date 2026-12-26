//! The lines and texts of a vector PDF page, to make a part from it (plan
//! phase 12). Reads the content streams, plain or deflated; text comes out
//! only where the file keeps it as readable strings.

use std::io::Read;

use crate::drawing::{Label, LineKind, SheetSource};
use crate::{Element, Error, Result};

/// Millimetres per point.
const MM: f64 = 25.4 / 72.0;
const MAX_STREAM: u64 = 32 * 1024 * 1024;
const MAX_ITEMS: usize = 200_000;

#[derive(Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    fn apply(&self, x: f64, y: f64) -> [f64; 2] {
        let m = self.0;
        [
            (m[0] * x + m[2] * y + m[4]) * MM,
            (m[1] * x + m[3] * y + m[5]) * MM,
        ]
    }

    fn after(&self, m: [f64; 6]) -> Matrix {
        let a = self.0;
        Matrix([
            m[0] * a[0] + m[1] * a[2],
            m[0] * a[1] + m[1] * a[3],
            m[2] * a[0] + m[3] * a[2],
            m[2] * a[1] + m[3] * a[3],
            m[4] * a[0] + m[5] * a[2] + a[4],
            m[4] * a[1] + m[5] * a[3] + a[5],
        ])
    }
}

#[derive(Clone)]
struct State {
    matrix: Matrix,
    width: f64,
    dashes: usize,
}

struct Stroke {
    element: Element,
    width: f64,
    dashes: usize,
}

enum Token<'a> {
    Number(f64),
    Text(String),
    Word(&'a str),
}

fn tokens(data: &[u8]) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    let delimiter = |c: u8| c.is_ascii_whitespace() || b"()<>[]{}/%".contains(&c);
    while i < data.len() && out.len() < 4 * MAX_ITEMS {
        let c = data[i];
        if c == b'%' {
            while i < data.len() && data[i] != b'\n' {
                i += 1;
            }
        } else if c == b'(' {
            let mut depth = 1;
            let mut bytes = Vec::new();
            i += 1;
            while i < data.len() && depth > 0 {
                match data[i] {
                    b'\\' => {
                        i += 1;
                        let next = data.get(i).copied().unwrap_or(b' ');
                        if (b'0'..=b'7').contains(&next) {
                            let mut value = 0_u32;
                            let mut digits = 0;
                            while digits < 3
                                && data.get(i).is_some_and(|d| (b'0'..=b'7').contains(d))
                            {
                                value = value * 8 + u32::from(data[i] - b'0');
                                i += 1;
                                digits += 1;
                            }
                            bytes.push(u8::try_from(value).unwrap_or(b'?'));
                            continue;
                        }
                        bytes.push(next);
                    }
                    b'(' => {
                        depth += 1;
                        bytes.push(b'(');
                    }
                    b')' => {
                        depth -= 1;
                        if depth > 0 {
                            bytes.push(b')');
                        }
                    }
                    other => bytes.push(other),
                }
                i += 1;
            }
            // Latin-1, as the simple encodings are.
            out.push(Token::Text(bytes.iter().map(|&b| char::from(b)).collect()));
            continue;
        } else if c.is_ascii_whitespace() || b"[]{}<>".contains(&c) {
            i += 1;
        } else {
            let start = i;
            i += 1;
            while i < data.len() && !delimiter(data[i]) {
                i += 1;
            }
            let word = std::str::from_utf8(&data[start..i]).unwrap_or("");
            match word.parse::<f64>() {
                Ok(n) if n.is_finite() => out.push(Token::Number(n)),
                _ => out.push(Token::Word(word)),
            }
            continue;
        }
        if c == b'%' || c == b'(' {
            continue;
        }
    }
    out
}

fn cubic(p: [[f64; 2]; 4]) -> Element {
    let points = (0..=16)
        .map(|k| {
            let t = f64::from(k) / 16.0;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            [
                (0..4).map(|i| w[i] * p[i][0]).sum(),
                (0..4).map(|i| w[i] * p[i][1]).sum(),
            ]
        })
        .collect();
    Element::Polyline {
        points,
        closed: false,
    }
}

/// The circle a closed path of curves draws, if it is one.
fn circle(curves: &[[[f64; 2]; 4]]) -> Option<Element> {
    if curves.len() < 4 {
        return None;
    }
    let points: Vec<[f64; 2]> = curves.iter().map(|c| c[0]).collect();
    #[allow(clippy::cast_precision_loss)]
    let n = points.len() as f64;
    let center = [
        points.iter().map(|p| p[0]).sum::<f64>() / n,
        points.iter().map(|p| p[1]).sum::<f64>() / n,
    ];
    let distance = |p: [f64; 2]| (p[0] - center[0]).hypot(p[1] - center[1]);
    let radius = points.iter().map(|p| distance(*p)).sum::<f64>() / n;
    let closed = curves
        .first()
        .zip(curves.last())
        .is_some_and(|(a, b)| (a[0][0] - b[3][0]).hypot(a[0][1] - b[3][1]) < radius * 0.01);
    let round = curves.iter().all(|c| {
        let middle = [
            (c[0][0] + 3.0 * c[1][0] + 3.0 * c[2][0] + c[3][0]) / 8.0,
            (c[0][1] + 3.0 * c[1][1] + 3.0 * c[2][1] + c[3][1]) / 8.0,
        ];
        (distance(c[0]) - radius).abs() < radius * 0.01
            && (distance(middle) - radius).abs() < radius * 0.01
    });
    (closed && round && radius > 1e-3).then_some(Element::Circle { center, radius })
}

#[derive(Default)]
struct Page {
    strokes: Vec<Stroke>,
    labels: Vec<Label>,
}

fn content(data: &[u8], page: &mut Page) {
    let mut state = State {
        matrix: Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        width: 1.0,
        dashes: 0,
    };
    let mut stack: Vec<State> = Vec::new();
    let mut numbers: Vec<f64> = Vec::new();
    let mut strings: Vec<String> = Vec::new();
    let (mut at, mut start) = ([0.0; 2], [0.0; 2]);
    let mut lines: Vec<Element> = Vec::new();
    let mut curves: Vec<[[f64; 2]; 4]> = Vec::new();
    // The text position and the line it began.
    let (mut text_at, mut line_at) = ([0.0; 2], [0.0; 2]);
    let mut leading = 0.0;
    for token in tokens(data) {
        let word = match token {
            Token::Number(n) => {
                numbers.push(n);
                continue;
            }
            Token::Text(t) => {
                strings.push(t);
                continue;
            }
            Token::Word(w) => w,
        };
        if word.starts_with('/') || word.is_empty() {
            continue;
        }
        let n = |back: usize| {
            numbers
                .len()
                .checked_sub(back)
                .and_then(|i| numbers.get(i))
                .copied()
                .unwrap_or(0.0)
        };
        let point = |back: usize| state.matrix.apply(n(back), n(back - 1));
        match word {
            "q" => stack.push(state.clone()),
            "Q" => state = stack.pop().unwrap_or(state),
            "cm" => {
                state.matrix = state.matrix.after([n(6), n(5), n(4), n(3), n(2), n(1)]);
            }
            "w" => state.width = n(1),
            "d" => state.dashes = numbers.len().saturating_sub(1),
            "m" => {
                at = point(2);
                start = at;
            }
            "l" => {
                let to = point(2);
                lines.push(Element::Line { a: at, b: to });
                at = to;
            }
            "c" => {
                let p = [at, point(6), point(4), point(2)];
                curves.push(p);
                at = p[3];
            }
            "h" => {
                if (at[0] - start[0]).hypot(at[1] - start[1]) > 1e-6 {
                    lines.push(Element::Line { a: at, b: start });
                }
                at = start;
            }
            "re" => {
                let (x, y, w, h) = (n(4), n(3), n(2), n(1));
                let corner = |x, y| state.matrix.apply(x, y);
                let c = [
                    corner(x, y),
                    corner(x + w, y),
                    corner(x + w, y + h),
                    corner(x, y + h),
                ];
                for i in 0..4 {
                    lines.push(Element::Line {
                        a: c[i],
                        b: c[(i + 1) % 4],
                    });
                }
            }
            "S" | "s" | "B" | "B*" | "b" | "b*" => {
                let mut found = std::mem::take(&mut lines);
                match circle(&curves) {
                    Some(c) => found.push(c),
                    None => found.extend(curves.iter().map(|c| cubic(*c))),
                }
                curves.clear();
                for element in found {
                    if page.strokes.len() < MAX_ITEMS {
                        page.strokes.push(Stroke {
                            element,
                            width: state.width,
                            dashes: state.dashes,
                        });
                    }
                }
            }
            "f" | "f*" | "F" | "n" => {
                lines.clear();
                curves.clear();
            }
            "BT" => {
                text_at = [0.0; 2];
                line_at = [0.0; 2];
            }
            "Tm" => {
                line_at = [n(2), n(1)];
                text_at = line_at;
            }
            "Td" | "TD" => {
                if word == "TD" {
                    leading = -n(1);
                }
                line_at = [line_at[0] + n(2), line_at[1] + n(1)];
                text_at = line_at;
            }
            "TL" => leading = n(1),
            "T*" => {
                line_at = [line_at[0], line_at[1] - leading];
                text_at = line_at;
            }
            "Tj" | "TJ" | "'" | "\"" => {
                let text = strings.concat().trim().to_owned();
                if !text.is_empty() && page.labels.len() < MAX_ITEMS {
                    page.labels.push(Label {
                        at: state.matrix.apply(text_at[0], text_at[1]),
                        text,
                    });
                }
            }
            _ => {}
        }
        numbers.clear();
        strings.clear();
    }
}

/// The streams of the file that hold drawing operators.
fn streams(bytes: &[u8]) -> Vec<Vec<u8>> {
    let find = |from: usize, needle: &[u8]| {
        bytes
            .get(from..)?
            .windows(needle.len())
            .position(|w| w == needle)
            .map(|i| i + from)
    };
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = find(from, b"stream") {
        let mut begin = at + 6;
        if bytes.get(begin) == Some(&b'\r') {
            begin += 1;
        }
        if bytes.get(begin) == Some(&b'\n') {
            begin += 1;
        }
        let Some(end) = find(begin, b"endstream") else {
            break;
        };
        from = end + 9;
        // The stream's dictionary is just before it.
        let head = &bytes[at.saturating_sub(400)..at];
        let head = String::from_utf8_lossy(head);
        let head = head.rsplit("obj").next().unwrap_or("");
        if head.contains("/Image") || head.contains("/FontFile") {
            continue;
        }
        let raw = &bytes[begin..end];
        if head.contains("FlateDecode") {
            let mut plain = Vec::new();
            let inflated = flate2::read::ZlibDecoder::new(raw)
                .take(MAX_STREAM)
                .read_to_end(&mut plain);
            if inflated.is_ok() || !plain.is_empty() {
                out.push(plain);
            }
        } else if !head.contains("/Filter") {
            out.push(raw.to_vec());
        }
    }
    out
}

pub fn read_sheet(bytes: &[u8]) -> Result<SheetSource> {
    if !bytes.starts_with(b"%PDF") {
        return Err(Error::new("not a PDF file"));
    }
    let mut page = Page::default();
    for data in streams(bytes) {
        content(&data, &mut page);
    }
    if page.strokes.is_empty() {
        return Err(Error::new(
            "the PDF has no vector lines: it is a scan or a picture, which this command does not read",
        ));
    }
    let thickest = page.strokes.iter().map(|s| s.width).fold(0.0, f64::max);
    let lines = page
        .strokes
        .into_iter()
        .map(|s| {
            let kind = if s.dashes >= 4 {
                LineKind::Centre
            } else if s.dashes > 0 {
                LineKind::Hidden
            } else if s.width < thickest * 0.7 {
                LineKind::Thin
            } else {
                LineKind::Main
            };
            (s.element, kind)
        })
        .collect();
    Ok(SheetSource {
        lines,
        labels: page.labels,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn pdf(content: &str) -> Vec<u8> {
        format!(
            "%PDF-1.4\n1 0 obj\n<< /Length {} >>\nstream\n{content}\nendstream\nendobj\n",
            content.len()
        )
        .into_bytes()
    }

    #[test]
    fn lines_circles_styles_and_texts_are_read() {
        let k = 0.552_284_75 * 10.0;
        let text = format!(
            "1 w 0 0 m 72 0 l 72 72 l h S [3 2] 0 d 0 36 m 72 36 l S [] 0 d 0.3 w 5 5 m 9 9 l S \
             1 w 46 36 m 46 {a} {b} 46 36 46 c {c} 46 26 {a} 26 36 c 26 {c} {c} 26 36 26 c \
             {b} 26 46 {c} 46 36 c S BT 36 -12 Td (72) Tj ET",
            a = 36.0 + k,
            b = 36.0 + k,
            c = 36.0 - k,
        );
        let sheet = read_sheet(&pdf(&text)).unwrap();
        let count = |k: LineKind| sheet.lines.iter().filter(|(_, x)| *x == k).count();
        assert_eq!(count(LineKind::Hidden), 1);
        assert_eq!(count(LineKind::Thin), 1);
        assert_eq!(count(LineKind::Main), 4);
        assert!(sheet.lines.iter().any(|(e, _)| matches!(e,
            Element::Circle { radius, .. } if (radius - 10.0 * MM).abs() < 0.01)));
        assert_eq!(sheet.labels[0].text, "72");
    }

    #[test]
    fn scans_and_other_files_are_refused() {
        assert!(read_sheet(b"hello").is_err());
        assert!(read_sheet(&pdf("q /Im0 Do Q")).is_err());
        assert!(read_sheet(b"%PDF-1.4\nstream\n(((((").is_err());
    }
}
