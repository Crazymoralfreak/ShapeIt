//! Changed by ShapeIt: checks a STEP file before it is parsed and resolved,
//! so a damaged or hostile file is refused instead of overflowing the
//! stack. The parser and the reference resolver below recurse once per
//! level of nesting and per reference followed; fuzzing found a file whose
//! `#125 = SURFACE_CURVE('', #125, …)` names itself and never returned.

use std::collections::HashMap;

use step_p21::ast::{EntityInstance, Name, Parameter};

use super::LoadError;

/// The deepest nesting of parentheses accepted. Exporters write fewer than
/// ten levels; the parser recurses once per level.
pub const MAX_NESTING: usize = 64;

/// The most digits accepted in an integer, an entity number or an
/// exponent. The parser reads them as `i64` and panics past 19 digits.
pub const MAX_DIGITS: usize = 18;

/// The longest chain of references accepted, from any entity to the last
/// one it leads to. Real parts and assemblies stay well under fifty.
pub const MAX_CHAIN: usize = 200;

/// Refuses text whose parentheses nest deeper than [`MAX_NESTING`], or
/// whose integers, entity numbers or exponents run longer than
/// [`MAX_DIGITS`]. Strings, binary literals and comments do not count, nor
/// do the digits after a decimal point.
pub fn check_nesting(text: &str) -> Result<(), LoadError> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut in_binary = false;
    let mut in_comment = false;
    let mut digits = 0usize;
    let mut fraction = false;
    let mut previous = '\0';
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let outside = !(in_string || in_binary || in_comment);
        if outside && c.is_ascii_digit() {
            if digits == 0 {
                fraction = previous == '.';
            }
            digits += 1;
            if digits > MAX_DIGITS && !fraction {
                return Err(LoadError::Conversion(format!(
                    "a number runs longer than {MAX_DIGITS} digits"
                )));
            }
        } else {
            digits = 0;
        }
        let before = previous;
        previous = c;
        match c {
            '/' if outside && chars.peek() == Some(&'*') => {
                chars.next();
                in_comment = true;
            }
            '/' if in_comment && before == '*' => in_comment = false,
            _ if in_comment || (in_binary && c != '"') => {}
            '"' => in_binary = !in_binary,
            '\'' if in_string => {
                // '' inside a string is a quote, not its end.
                if chars.peek() == Some(&'\'') {
                    chars.next();
                } else {
                    in_string = false;
                }
            }
            '\'' => in_string = true,
            '(' if !in_string => {
                depth += 1;
                if depth > MAX_NESTING {
                    return Err(LoadError::Conversion(format!(
                        "parentheses nest deeper than {MAX_NESTING} levels"
                    )));
                }
            }
            ')' if !in_string => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(())
}

fn references(parameter: &Parameter, out: &mut Vec<u64>) {
    // Iterative: parameters may nest up to MAX_NESTING, but no recursion is
    // needed to walk them.
    let mut stack = vec![parameter];
    while let Some(p) = stack.pop() {
        match p {
            Parameter::Ref(Name::Entity(id)) => out.push(*id),
            Parameter::Typed { parameter, .. } => stack.push(parameter),
            Parameter::List(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
}

/// Refuses entities that reach themselves through references, or whose
/// chains of references are longer than [`MAX_CHAIN`].
pub fn check_references(entities: &[EntityInstance]) -> Result<(), LoadError> {
    let mut edges: HashMap<u64, Vec<u64>> = HashMap::with_capacity(entities.len());
    for entity in entities {
        let mut out = Vec::new();
        let id = match entity {
            EntityInstance::Simple { id, record } => {
                references(&record.parameter, &mut out);
                *id
            }
            EntityInstance::Complex { id, subsuper } => {
                for record in &subsuper.0 {
                    references(&record.parameter, &mut out);
                }
                *id
            }
        };
        edges.entry(id).or_default().extend(out);
    }
    // Depth-first from every entity, without recursion: 1 = on the path,
    // 2 = done. `longest` is the longest chain below a finished entity.
    let mut state: HashMap<u64, u8> = HashMap::with_capacity(edges.len());
    let mut longest: HashMap<u64, usize> = HashMap::with_capacity(edges.len());
    for &start in edges.keys() {
        if state.contains_key(&start) {
            continue;
        }
        // (entity, index of the next reference to follow)
        let mut path: Vec<(u64, usize)> = vec![(start, 0)];
        state.insert(start, 1);
        while let Some((id, next)) = path.last_mut() {
            let id = *id;
            let targets = edges.get(&id).map_or(&[][..], Vec::as_slice);
            if let Some(&target) = targets.get(*next) {
                *next += 1;
                match state.get(&target) {
                    Some(1) => {
                        return Err(LoadError::Conversion(format!(
                            "#{target} refers back to itself through its references"
                        )));
                    }
                    Some(_) => {}
                    None if edges.contains_key(&target) => {
                        if path.len() >= MAX_CHAIN {
                            return Err(LoadError::Conversion(format!(
                                "a chain of references is longer than {MAX_CHAIN}"
                            )));
                        }
                        state.insert(target, 1);
                        path.push((target, 0));
                    }
                    // A reference to no entity: the resolver reports it.
                    None => {}
                }
            } else {
                let below = targets
                    .iter()
                    .filter_map(|t| longest.get(t))
                    .max()
                    .map_or(0, |l| l + 1);
                if below > MAX_CHAIN {
                    return Err(LoadError::Conversion(format!(
                        "a chain of references is longer than {MAX_CHAIN}"
                    )));
                }
                longest.insert(id, below);
                state.insert(id, 2);
                path.pop();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(text: &str) -> Vec<EntityInstance> {
        let file = format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('X'));\nENDSEC;\nDATA;\n{text}\nENDSEC;\nEND-ISO-10303-21;\n"
        );
        step_p21::parser::parse(&file).unwrap().data[0]
            .entities
            .clone()
    }

    #[test]
    fn cycles_and_long_chains_are_refused() {
        assert!(check_references(&data("#1 = A(#2);\n#2 = B(#3, 'x');\n#3 = C(1.0);")).is_ok());
        assert!(
            check_references(&data(
                "#125 = SURFACE_CURVE('', #125, (#1), .X.);\n#1 = A(1);"
            ))
            .is_err()
        );
        assert!(check_references(&data("#1 = A((#2));\n#2 = B(C(#3));\n#3 = D(#1);")).is_err());
        let chain: String = (1..=MAX_CHAIN + 5)
            .map(|i| format!("#{i} = A(#{});\n", i + 1))
            .collect();
        assert!(check_references(&data(&chain)).is_err());
        let short: String = (1..=MAX_CHAIN / 2)
            .map(|i| format!("#{i} = A(#{});\n", i + 1))
            .collect();
        assert!(check_references(&data(&short)).is_ok());
        // Shared parts are not cycles.
        assert!(check_references(&data("#1 = A(#3, #2);\n#2 = B(#3);\n#3 = C(0);")).is_ok());
    }

    #[test]
    fn deep_nesting_is_refused_outside_strings() {
        let deep = format!(
            "#1 = A({}1{});",
            "(".repeat(MAX_NESTING + 1),
            ")".repeat(MAX_NESTING + 1)
        );
        assert!(check_nesting(&deep).is_err());
        let quoted = format!("#1 = A('{}');", "(".repeat(MAX_NESTING * 2));
        assert!(check_nesting(&quoted).is_ok());
        assert!(check_nesting("#1 = A('it''s (', ((1)));").is_ok());
    }

    #[test]
    fn numbers_too_long_for_the_parser_are_refused() {
        assert!(check_nesting("#1 = A(12345678901234567890);").is_err());
        assert!(check_nesting("#12345678901234567890 = A(1);").is_err());
        assert!(check_nesting("#1 = A(1.0E12345678901234567890);").is_err());
        // Long fractions, strings, binaries and comments are fine.
        assert!(check_nesting("#1 = A(0.12345678901234567890123, 1.5E-7);").is_ok());
        assert!(check_nesting("#1 = A('12345678901234567890');").is_ok());
        assert!(check_nesting("#1 = A(\"012345678901234567890123ABC\");").is_ok());
        assert!(check_nesting("/* 12345678901234567890 ( */ #1 = A(1);").is_ok());
    }
}
