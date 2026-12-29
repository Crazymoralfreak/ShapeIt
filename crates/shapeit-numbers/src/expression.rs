//! Expressions in number fields (FR 4.1.4): `40/2`, `2*(10+3,5)`,
//! `sqrt(2)*10`, `width - 2*wall`. Numbers take the decimal comma or
//! point; function arguments are separated by `;` (plan §2.6). Angles in
//! `sin`, `cos` and `tan` are degrees.

use crate::{NumberError, parse};

/// Why an expression has no value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpressionError {
    Number(NumberError),
    /// A name that is neither a variable nor a function.
    Unknown(String),
    /// Something that does not fit where it is, at a character position.
    Syntax(usize),
    /// Division by zero, a root of a negative number, and the like.
    NoValue,
}

impl std::fmt::Display for ExpressionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExpressionError::Number(e) => e.fmt(f),
            ExpressionError::Unknown(name) => write!(f, "unknown name {name}"),
            ExpressionError::Syntax(at) => write!(f, "unexpected text at {at}"),
            ExpressionError::NoValue => f.write_str("the expression has no value"),
        }
    }
}

impl std::error::Error for ExpressionError {}

impl ExpressionError {
    pub fn message_key(&self) -> &'static str {
        match self {
            ExpressionError::Number(e) => e.message_key(),
            ExpressionError::Unknown(_) => "expression-unknown",
            ExpressionError::Syntax(_) => "expression-syntax",
            ExpressionError::NoValue => "expression-no-value",
        }
    }
}

/// The value of `text`; names are looked up with `variable`.
pub fn evaluate(
    text: &str,
    variable: &dyn Fn(&str) -> Option<f64>,
) -> Result<f64, ExpressionError> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser {
        chars: &chars,
        at: 0,
        variable,
    };
    p.skip();
    if p.at == chars.len() {
        return Err(ExpressionError::Number(NumberError::Empty));
    }
    let value = p.sum()?;
    p.skip();
    if p.at != chars.len() {
        return Err(ExpressionError::Syntax(p.at));
    }
    if value.is_finite() {
        Ok(value)
    } else {
        Err(ExpressionError::NoValue)
    }
}

/// [`evaluate`] without variables.
pub fn evaluate_plain(text: &str) -> Result<f64, ExpressionError> {
    evaluate(text, &|_| None)
}

struct Parser<'a> {
    chars: &'a [char],
    at: usize,
    variable: &'a dyn Fn(&str) -> Option<f64>,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip();
        self.chars.get(self.at).copied()
    }

    fn sum(&mut self) -> Result<f64, ExpressionError> {
        let mut v = self.product()?;
        loop {
            match self.peek() {
                Some('+') => {
                    self.at += 1;
                    v += self.product()?;
                }
                Some('-' | '−') => {
                    self.at += 1;
                    v -= self.product()?;
                }
                _ => return Ok(v),
            }
        }
    }

    fn product(&mut self) -> Result<f64, ExpressionError> {
        let mut v = self.unary()?;
        loop {
            match self.peek() {
                Some('*' | '×' | '·') => {
                    self.at += 1;
                    v *= self.unary()?;
                }
                Some('/' | '÷' | ':') => {
                    self.at += 1;
                    let d = self.unary()?;
                    if d == 0.0 {
                        return Err(ExpressionError::NoValue);
                    }
                    v /= d;
                }
                _ => return Ok(v),
            }
        }
    }

    /// `-2^2` is `-(2^2)`; `2^-1` is a half; `^` binds to the right.
    fn power(&mut self) -> Result<f64, ExpressionError> {
        let base = self.primary()?;
        if self.peek() == Some('^') {
            self.at += 1;
            let e = self.unary()?;
            return Ok(base.powf(e));
        }
        Ok(base)
    }

    fn unary(&mut self) -> Result<f64, ExpressionError> {
        match self.peek() {
            Some('-' | '−') => {
                self.at += 1;
                Ok(-self.unary()?)
            }
            Some('+') => {
                self.at += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn primary(&mut self) -> Result<f64, ExpressionError> {
        let Some(c) = self.peek() else {
            return Err(ExpressionError::Syntax(self.at));
        };
        if c == '(' {
            self.at += 1;
            let v = self.sum()?;
            if self.peek() != Some(')') {
                return Err(ExpressionError::Syntax(self.at));
            }
            self.at += 1;
            return Ok(v);
        }
        if c.is_ascii_digit() || c == '.' || c == ',' {
            let start = self.at;
            while let Some(&c) = self.chars.get(self.at) {
                let exponent_sign = matches!(c, '+' | '-')
                    && self.at > start
                    && matches!(self.chars[self.at - 1], 'e' | 'E');
                if c.is_ascii_digit()
                    || c == '.'
                    || c == ','
                    || matches!(c, 'e' | 'E')
                    || exponent_sign
                {
                    self.at += 1;
                } else {
                    break;
                }
            }
            let text: String = self.chars[start..self.at].iter().collect();
            return parse(&text).map_err(ExpressionError::Number);
        }
        if c.is_alphabetic() || c == '_' {
            let start = self.at;
            while self
                .chars
                .get(self.at)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
            {
                self.at += 1;
            }
            let name: String = self.chars[start..self.at].iter().collect();
            if self.peek() == Some('(') {
                self.at += 1;
                let mut args = Vec::new();
                if self.peek() != Some(')') {
                    loop {
                        args.push(self.sum()?);
                        match self.peek() {
                            Some(';') => self.at += 1,
                            Some(')') => break,
                            _ => return Err(ExpressionError::Syntax(self.at)),
                        }
                    }
                }
                self.at += 1;
                return function(&name, &args);
            }
            return match name.to_lowercase().as_str() {
                "pi" | "π" => Ok(std::f64::consts::PI),
                _ => (self.variable)(&name).ok_or(ExpressionError::Unknown(name)),
            };
        }
        Err(ExpressionError::Syntax(self.at))
    }
}

fn function(name: &str, args: &[f64]) -> Result<f64, ExpressionError> {
    let one = |f: fn(f64) -> f64| match args {
        [x] => Ok(f(*x)),
        _ => Err(ExpressionError::Syntax(0)),
    };
    let v = match name.to_lowercase().as_str() {
        "sqrt" => match args {
            [x] if *x >= 0.0 => Ok(x.sqrt()),
            [_] => Err(ExpressionError::NoValue),
            _ => Err(ExpressionError::Syntax(0)),
        },
        "abs" => one(f64::abs),
        "sin" => one(|x| x.to_radians().sin()),
        "cos" => one(|x| x.to_radians().cos()),
        "tan" => one(|x| x.to_radians().tan()),
        "round" => one(f64::round),
        "floor" => one(f64::floor),
        "ceil" => one(f64::ceil),
        "min" if !args.is_empty() => Ok(args.iter().copied().fold(f64::INFINITY, f64::min)),
        "max" if !args.is_empty() => Ok(args.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        _ => Err(ExpressionError::Unknown(name.to_owned())),
    }?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(ExpressionError::NoValue)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_with_both_separators() {
        assert_eq!(evaluate_plain("40/2").unwrap(), 20.0);
        assert_eq!(evaluate_plain("2*(10+3,5)").unwrap(), 27.0);
        assert_eq!(evaluate_plain(" -2^2 ").unwrap(), -4.0);
        assert_eq!(evaluate_plain("2^3^2").unwrap(), 512.0);
        assert_eq!(evaluate_plain("1,5e2 + 0.5").unwrap(), 150.5);
        assert_eq!(evaluate_plain("10 − 3").unwrap(), 7.0);
        assert!((evaluate_plain("sqrt(2)*10").unwrap() - 14.142135623730951).abs() < 1e-12);
        assert!((evaluate_plain("sin(30)").unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(evaluate_plain("max(3; 7,5; 2)").unwrap(), 7.5);
    }

    #[test]
    fn names_and_errors() {
        let vars = |n: &str| match n {
            "width" => Some(40.0),
            "wall" => Some(2.5),
            _ => None,
        };
        assert_eq!(evaluate("width - 2*wall", &vars).unwrap(), 35.0);
        assert_eq!(
            evaluate("depth", &vars),
            Err(ExpressionError::Unknown("depth".into()))
        );
        assert_eq!(evaluate_plain("1/0"), Err(ExpressionError::NoValue));
        assert_eq!(evaluate_plain("sqrt(-1)"), Err(ExpressionError::NoValue));
        assert!(matches!(
            evaluate_plain("2 +"),
            Err(ExpressionError::Syntax(_))
        ));
        assert!(matches!(
            evaluate_plain("(2"),
            Err(ExpressionError::Syntax(_))
        ));
        assert!(matches!(
            evaluate_plain(""),
            Err(ExpressionError::Number(NumberError::Empty))
        ));
        assert!(matches!(
            evaluate_plain("1,2.3"),
            Err(ExpressionError::Number(_))
        ));
    }
}
