//! The text of STEP and IFC files (ISO 10303-21): numbered entities with
//! their arguments.

use std::collections::BTreeMap;

use crate::{Error, Result};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Ref(usize),
    Number(f64),
    Text(String),
    Word(String),
    List(Vec<Value>),
    /// A value with its type written before it: `IFCLABEL('x')`.
    Typed(Vec<Value>),
    Nothing,
}

pub(crate) struct Entity {
    /// Empty for a complex entity, whose types are in `parts`.
    pub kind: String,
    pub args: Vec<Value>,
    pub parts: Vec<(String, Vec<Value>)>,
}

/// How deep lists and references may nest.
const DEPTH: usize = 40;

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        loop {
            while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
                self.at += 1;
            }
            if self.text[self.at.min(self.text.len())..].starts_with(b"/*") {
                let rest = &self.text[self.at + 2..];
                let end = rest.windows(2).position(|w| w == b"*/");
                self.at = end.map_or(self.text.len(), |e| self.at + 2 + e + 2);
                continue;
            }
            return;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.space();
        self.text.get(self.at).copied()
    }

    fn word(&mut self) -> String {
        let from = self.at;
        while self
            .text
            .get(self.at)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.text[from..self.at]).to_ascii_uppercase()
    }

    fn string(&mut self) -> String {
        let mut raw = Vec::new();
        self.at += 1;
        while let Some(&c) = self.text.get(self.at) {
            self.at += 1;
            if c == b'\'' {
                if self.text.get(self.at) == Some(&b'\'') {
                    self.at += 1;
                } else {
                    break;
                }
            }
            raw.push(c);
        }
        decode(&String::from_utf8_lossy(&raw))
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > DEPTH {
            return None;
        }
        match self.peek()? {
            b'#' => {
                self.at += 1;
                self.word().parse().ok().map(Value::Ref)
            }
            b'\'' => Some(Value::Text(self.string())),
            b'(' => self.list(depth).map(Value::List),
            b'$' | b'*' => {
                self.at += 1;
                Some(Value::Nothing)
            }
            b'.' => {
                self.at += 1;
                let word = self.word();
                self.at += 1;
                Some(Value::Word(word))
            }
            b'"' => {
                self.at += 1;
                while self.text.get(self.at).is_some_and(|c| *c != b'"') {
                    self.at += 1;
                }
                self.at += 1;
                Some(Value::Nothing)
            }
            c if c.is_ascii_digit() || c == b'-' || c == b'+' => {
                let from = self.at;
                while self
                    .text
                    .get(self.at)
                    .is_some_and(|c| c.is_ascii_digit() || b".eE+-".contains(c))
                {
                    self.at += 1;
                }
                std::str::from_utf8(&self.text[from..self.at])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Value::Number)
            }
            c if c.is_ascii_alphabetic() => {
                self.word();
                if self.peek()? == b'(' {
                    self.list(depth).map(Value::Typed)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn list(&mut self, depth: usize) -> Option<Vec<Value>> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            match self.peek()? {
                b')' => {
                    self.at += 1;
                    return Some(out);
                }
                b',' => self.at += 1,
                _ => out.push(self.value(depth + 1)?),
            }
        }
    }
}

/// `\X2\0414\X0\` and `\X\C4` back into letters.
fn decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(after) = rest.strip_prefix("\\X2\\") {
            let end = after.find("\\X0\\").unwrap_or(after.len());
            let hex: Vec<char> = after[..end].chars().collect();
            let units = hex
                .chunks(4)
                .filter_map(|c| u16::from_str_radix(&c.iter().collect::<String>(), 16).ok());
            out.extend(char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')));
            rest = after.get(end + 4..).unwrap_or("");
        } else if let Some(after) = rest.strip_prefix("\\X\\") {
            let code = after.get(..2).and_then(|h| u8::from_str_radix(h, 16).ok());
            out.extend(code.map(char::from));
            rest = after.get(2..).unwrap_or("");
        } else if let Some(after) = rest.strip_prefix("\\\\") {
            out.push('\\');
            rest = after;
        } else {
            out.push('\\');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn parse(bytes: &[u8], format: &str) -> Result<BTreeMap<usize, Entity>> {
    let data = bytes
        .windows(5)
        .position(|w| w == b"DATA;")
        .ok_or_else(|| {
            Error::new(format!(
                "this is not an {format} file: it has no data section"
            ))
        })?;
    let mut p = Parser {
        text: bytes,
        at: data + 5,
    };
    let mut out = BTreeMap::new();
    while p.peek() == Some(b'#') {
        p.at += 1;
        let id: usize = p
            .word()
            .parse()
            .map_err(|_| Error::new(format!("the {format} file is damaged")))?;
        let damaged = || Error::new(format!("the {format} file is damaged at #{id}"));
        if p.peek() != Some(b'=') {
            return Err(damaged());
        }
        p.at += 1;
        p.space();
        let kind = p.word();
        let entity = if kind.is_empty() {
            // A complex entity: several types in one pair of brackets.
            if p.peek() != Some(b'(') {
                return Err(damaged());
            }
            p.at += 1;
            let mut parts = Vec::new();
            while p.peek().is_some_and(|c| c != b')') {
                let part = p.word();
                if part.is_empty() || p.peek() != Some(b'(') {
                    return Err(damaged());
                }
                parts.push((part, p.list(0).ok_or_else(damaged)?));
            }
            p.at += 1;
            Entity {
                kind,
                args: Vec::new(),
                parts,
            }
        } else {
            if p.peek() != Some(b'(') {
                return Err(damaged());
            }
            Entity {
                kind,
                args: p.list(0).ok_or_else(damaged)?,
                parts: Vec::new(),
            }
        };
        out.insert(id, entity);
        if p.peek() == Some(b';') {
            p.at += 1;
        }
    }
    Ok(out)
}
