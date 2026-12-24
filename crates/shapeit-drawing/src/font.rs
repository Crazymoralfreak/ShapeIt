//! A single-stroke lettering after ГОСТ 2.304, our own, so drawings look
//! the same in every format with no font files. A glyph is polylines
//! separated by spaces; each point is two digits, x in 0..=4 and y in
//! 0..=6 (letters are 6 units tall). Small letters are drawn as capitals.

use crate::P2;

fn glyph(c: char) -> &'static str {
    match c {
        '0' => "103041453616050110",
        '1' => "142620 1030",
        '2' => "05163645440040",
        '3' => "05163645443313 334241301001",
        '4' => "30360242",
        '5' => "460603334241301001",
        '6' => "4536160501103041423303",
        '7' => "064610",
        '8' => "13040516364544331302011030414233",
        '9' => "0110304145361605041343",
        'A' | 'А' => "0004264440 0242",
        'B' | 'В' => "00063645443303 3342413000",
        'C' | 'С' => "4536160501103041",
        'D' => "00062644422000",
        'E' | 'Е' => "46060040 0333",
        'F' => "460600 0333",
        'G' => "45361605011030414323",
        'H' | 'Н' => "0600 4640 0343",
        'I' => "1636 2620 1030",
        'J' => "4641301001",
        'K' | 'К' => "0600 4603 1340",
        'L' => "060040",
        'M' | 'М' => "0006234640",
        'N' => "00064046",
        'O' | 'О' => "103041453616050110",
        'P' | 'Р' => "00063645443303",
        'Q' => "103041453616050110 2240",
        'R' => "00063645443303 2340",
        'S' => "453616050413334241301001",
        'T' | 'Т' => "0646 2620",
        'U' => "060110304146",
        'V' => "062046",
        'W' => "0610233046",
        'X' | 'Х' => "0046 0640",
        'Y' => "062346 2320",
        'Z' => "06460040",
        'Б' => "4606003041423303",
        'Г' => "000646",
        'Д' => "0001 000040 4041 1014264640",
        'Ё' => "45050040 0333 1617 3637",
        'Ж' => "2620 0046 0640",
        'З' => "05163645443313 334241301001",
        'И' => "06004640",
        'Й' => "05004540 1626 2636",
        'Л' => "0010132646 4640",
        'П' => "00064640",
        'У' => "062346 4610",
        'Ф' => "2620 16051202 0213334445361605 ",
        'Ц' => "0601313646 3141 4140",
        'Ч' => "060313334346 4640",
        'Ш' => "06004046 2620",
        'Щ' => "0601313136 2621 3141 4140 4641",
        'Ъ' => "0616103041423313",
        'Ы' => "0600102021221303 4640",
        'Ь' => "06003041423303",
        'Э' => "0516364541301001 1343",
        'Ю' => "0600 0323 2231404445363525242122",
        'Я' => "40461605041343 2300",
        '.' => "2021",
        ',' => "2110",
        ':' => "2122 2425",
        '-' | '–' | '—' | '−' => "1333",
        '+' => "1333 2224",
        '=' => "1232 1434",
        '/' => "0046",
        '(' => "36242230",
        ')' => "16242210",
        '×' => "1234 1432",
        '°' => "1516262515",
        '±' => "1434 2325 1232",
        '⌀' => "1232434435241302 0046",
        '%' => "0046 0506161505 3031414030",
        '"' | '«' | '»' => "1416 3436",
        '\'' => "2426",
        '_' => "0040",
        '№' => "00062026 3343453533 3242",
        _ => "",
    }
}

/// The advance of one letter in units.
const ADVANCE: f64 = 5.4;

fn upper(c: char) -> char {
    c.to_uppercase().next().unwrap_or(c)
}

/// The width of `text` with letters `height` tall.
pub fn width(text: &str, height: f64) -> f64 {
    let n = text.chars().count();
    if n == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let units = (n - 1) as f64 * ADVANCE + 4.0;
    units * height / 6.0
}

/// The strokes of `text`, from the left end of its base line.
pub fn strokes(text: &str, height: f64) -> Vec<[P2; 2]> {
    let unit = height / 6.0;
    let mut out = Vec::new();
    for (i, c) in text.chars().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let x0 = i as f64 * ADVANCE;
        for line in glyph(upper(c)).split_whitespace() {
            let points: Vec<P2> = line
                .as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|d| {
                    [
                        (x0 + f64::from(d[0].saturating_sub(b'0'))) * unit,
                        f64::from(d[1].saturating_sub(b'0')) * unit,
                    ]
                })
                .collect();
            out.extend(points.windows(2).map(|w| [w[0], w[1]]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_of_both_alphabets_has_strokes() {
        for c in ('A'..='Z')
            .chain('А'..='Я')
            .chain('0'..='9')
            .chain("Ё.,:-+=/()×°±⌀%№".chars())
        {
            let strokes = strokes(&c.to_string(), 6.0);
            assert!(!strokes.is_empty(), "{c}");
            for p in strokes.iter().flatten() {
                assert!(p[0] >= 0.0 && p[0] <= 4.0, "{c} {p:?}");
                assert!(p[1] >= 0.0 && p[1] <= 7.0, "{c} {p:?}");
            }
        }
        // A line of a letter is pairs of digits, two points at least: a
        // digit left over would be a stroke that is never drawn.
        for c in ('A'..='Z')
            .chain('А'..='Я')
            .chain('0'..='9')
            .chain("Ё.,:-–—−+=/()×°±⌀%№\"«»'_".chars())
        {
            for line in glyph(c).split_whitespace() {
                assert!(line.len() >= 4 && line.len() % 2 == 0, "{c} {line}");
            }
            assert!(!glyph(c).is_empty(), "{c}");
        }
        assert_eq!(strokes("a", 6.0), strokes("A", 6.0));
        assert!(width("10", 3.5) > width("1", 3.5));
    }
}
