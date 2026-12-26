//! Numbers typed by people.
//!
//! Every number field of ShapeIt and every number inside an expression goes
//! through [`parse`]. It takes the decimal comma and the decimal point
//! alike: `2,5` and `2.5` are the same number, so Russian users do not have
//! to switch their habit. Because of that, a comma or a point is never a
//! thousands separator; spaces are (`12 500,5`). Function arguments in
//! expressions are separated by `;` (plan §2.6).

use std::fmt;

mod expression;
pub use expression::{ExpressionError, evaluate, evaluate_plain};

/// Why the text is not a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberError {
    Empty,
    /// More than one decimal separator, e.g. `1,2.3`.
    SeveralSeparators,
    /// Characters that are not part of a number.
    Invalid,
    /// Too large for the program.
    OutOfRange,
}

impl fmt::Display for NumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NumberError::Empty => "no number",
            NumberError::SeveralSeparators => "more than one decimal separator",
            NumberError::Invalid => "not a number",
            NumberError::OutOfRange => "number out of range",
        })
    }
}

impl std::error::Error for NumberError {}

impl NumberError {
    /// Fluent key of the message for the user.
    pub fn message_key(self) -> &'static str {
        match self {
            NumberError::Empty => "number-empty",
            NumberError::SeveralSeparators => "number-several-separators",
            NumberError::Invalid => "number-invalid",
            NumberError::OutOfRange => "number-out-of-range",
        }
    }
}

fn is_group_space(c: char) -> bool {
    matches!(c, ' ' | '\u{00A0}' | '\u{202F}' | '\u{2009}')
}

/// Parses a number written with a decimal comma or point, optional sign
/// (`-`, `+` or the minus sign `−`), spaces between digit groups and an
/// exponent (`1,5e3`).
pub fn parse(text: &str) -> Result<f64, NumberError> {
    let text = text.trim_matches(|c: char| c.is_whitespace());
    if text.is_empty() {
        return Err(NumberError::Empty);
    }

    let mut normalized = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    if let Some(&c) = chars.peek() {
        match c {
            '-' | '\u{2212}' => {
                normalized.push('-');
                chars.next();
            }
            '+' => {
                chars.next();
            }
            _ => {}
        }
    }

    let mut digits = 0usize;
    let mut separators = 0usize;
    let mut exponent = false;
    let mut previous_digit = false;
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' => {
                normalized.push(c);
                digits += 1;
                previous_digit = true;
            }
            ',' | '.' if !exponent => {
                separators += 1;
                if separators > 1 {
                    return Err(NumberError::SeveralSeparators);
                }
                normalized.push('.');
                previous_digit = false;
            }
            c if is_group_space(c) && !exponent => {
                // Only between digits: "12 500", not "12 ,5" or "1  2".
                let next_digit = chars.peek().is_some_and(char::is_ascii_digit);
                if !(previous_digit && next_digit && separators == 0) {
                    return Err(NumberError::Invalid);
                }
                previous_digit = false;
            }
            'e' | 'E' if digits > 0 && !exponent => {
                exponent = true;
                normalized.push('e');
                if let Some(&sign) = chars.peek()
                    && matches!(sign, '-' | '+' | '\u{2212}')
                {
                    normalized.push(if sign == '+' { '+' } else { '-' });
                    chars.next();
                }
                if !chars.peek().is_some_and(char::is_ascii_digit) {
                    return Err(NumberError::Invalid);
                }
                previous_digit = false;
            }
            _ => return Err(NumberError::Invalid),
        }
    }
    if digits == 0 {
        return Err(NumberError::Invalid);
    }

    let value: f64 = normalized.parse().map_err(|_| NumberError::Invalid)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(NumberError::OutOfRange)
    }
}

/// Writes `value` with at most `max_decimals` digits after the separator,
/// without trailing zeros, with a decimal comma when `comma` is set (the
/// Russian interface) and a point otherwise.
pub fn format(value: f64, max_decimals: usize, comma: bool) -> String {
    let mut text = std::format!("{value:.max_decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    if comma {
        text = text.replace('.', ",");
    }
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn comma_and_point_are_the_same() {
        assert_eq!(parse("2,5"), Ok(2.5));
        assert_eq!(parse("2.5"), Ok(2.5));
        assert_eq!(parse(",5"), Ok(0.5));
        assert_eq!(parse("5,"), Ok(5.0));
    }

    #[test]
    fn signs_spaces_and_exponents() {
        assert_eq!(parse("  -12 500,25 "), Ok(-12500.25));
        assert_eq!(parse("\u{2212}3"), Ok(-3.0));
        assert_eq!(parse("+4"), Ok(4.0));
        assert_eq!(parse("1\u{00A0}000"), Ok(1000.0));
        assert_eq!(parse("1,5e3"), Ok(1500.0));
        assert_eq!(parse("2E-2"), Ok(0.02));
    }

    #[test]
    fn mistakes_are_reported() {
        assert_eq!(parse(""), Err(NumberError::Empty));
        assert_eq!(parse("   "), Err(NumberError::Empty));
        assert_eq!(parse("1,2.3"), Err(NumberError::SeveralSeparators));
        assert_eq!(parse("1,234,567"), Err(NumberError::SeveralSeparators));
        for bad in [
            "abc", "1 ,5", "1  2", "12 5,5 0", "e5", "1e", "1e+", "-", ",", "inf", "NaN", "5мм",
        ] {
            assert_eq!(parse(bad), Err(NumberError::Invalid), "{bad:?}");
        }
        assert_eq!(parse("1e999"), Err(NumberError::OutOfRange));
    }

    #[test]
    fn formatting() {
        assert_eq!(format(2.5, 3, true), "2,5");
        assert_eq!(format(2.5, 3, false), "2.5");
        assert_eq!(format(10.0, 3, true), "10");
        assert_eq!(format(-0.0001, 3, true), "0");
        assert_eq!(format(1.23456, 2, false), "1.23");
    }

    proptest! {
        #[test]
        fn formatted_numbers_parse_back(v in -1.0e9f64..1.0e9, comma: bool) {
            let text = format(v, 6, comma);
            let back = parse(&text).unwrap();
            prop_assert!((back - v).abs() <= 1e-6 * v.abs().max(1.0));
        }

        #[test]
        fn parse_never_panics(s in "\\PC{0,24}") {
            let _ = parse(&s);
        }
    }
}
