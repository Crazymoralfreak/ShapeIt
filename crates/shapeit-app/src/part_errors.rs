//! What the part library says when it cannot make a part, in the user's
//! language. The library speaks English to scripts and the assistant; the
//! card shows the same sentence translated, with its numbers kept.

use shapeit_i18n::Localizer;
use shapeit_library::Generator;

/// A sentence of the library as it is written there, and its key.
struct Said {
    text: &'static str,
    label_key: &'static str,
}

const SAID: &[Said] = &[
    Said {
        text: "the key is {length} mm long; it needs more than its width {width} mm",
        label_key: "part-error-key-short",
    },
    Said {
        text: "give a radial or an axial load",
        label_key: "part-error-load-missing",
    },
    Said {
        text: "the pulleys are too close for a belt between them",
        label_key: "part-error-pulleys-close",
    },
    Said {
        text: "{name} must be from {lo} to {hi} mm, not {v}",
        label_key: "part-error-case-range",
    },
    Said {
        text: "the board has no size",
        label_key: "part-error-board-empty",
    },
    Said {
        text: "the board's thickness must be from 0.1 to 20 mm",
        label_key: "part-error-board-thickness",
    },
    Said {
        text: "this thread is too long to show turn by turn",
        label_key: "part-error-thread-long",
    },
    Said {
        text: "there is no thread {name}",
        label_key: "part-error-no-thread",
    },
    Said {
        text: "a {} screw needs to be at least {} mm long",
        label_key: "part-error-screw-short",
    },
    Said {
        text: "there is no set screw {}",
        label_key: "part-error-no-set-screw",
    },
    Said {
        text: "there is no property class {class_name}",
        label_key: "part-error-no-class",
    },
    Said {
        text: "there is no material {plate_name}",
        label_key: "part-error-no-material",
    },
    Said {
        text: "there is no spring washer {name}",
        label_key: "part-error-no-spring-washer",
    },
    Said {
        text: "there is no standard key for a shaft of {d} mm; keys are for 6 to 75 mm",
        label_key: "part-error-no-key",
    },
    Said {
        text: "a {}×{} key needs to be at least {} mm long",
        label_key: "part-error-key-min",
    },
    Said {
        text: "a frame needs at least one line",
        label_key: "part-error-frame-empty",
    },
    Said {
        text: "the rotation must be a number",
        label_key: "part-error-frame-rotation",
    },
    Said {
        text: "line {} has no length",
        label_key: "part-error-frame-line",
    },
    Said {
        text: "a bore of {bore} mm leaves no rim; make it less than {:.1} mm",
        label_key: "part-error-bore-rim",
    },
    Said {
        text: "there is no bearing {name}",
        label_key: "part-error-no-bearing",
    },
    Said {
        text: "the outer diameter {outer_d} mm must be more than the bore {d} mm",
        label_key: "part-error-outer-bore",
    },
    Said {
        text: "{z} teeth of module {m} leave no body; use more teeth",
        label_key: "part-error-teeth-no-body",
    },
    Said {
        text: "the teeth come to a point; use less profile shift",
        label_key: "part-error-teeth-point",
    },
    Said {
        text: "the teeth overlap at the root",
        label_key: "part-error-teeth-overlap",
    },
    Said {
        text: "the grooves do not fit this pulley",
        label_key: "part-error-grooves",
    },
    Said {
        text: "{z} teeth are too few for {}",
        label_key: "part-error-teeth-few",
    },
    Said {
        text: "there is no belt {name}",
        label_key: "part-error-no-belt",
    },
    Said {
        text: "there is no chain {name}",
        label_key: "part-error-no-chain",
    },
    Said {
        text: "{} has no parameter {name}",
        label_key: "part-error-no-parameter",
    },
    Said {
        text: "`{name}` is not a number",
        label_key: "part-error-not-number",
    },
    Said {
        text: "`{name}` must be a whole number",
        label_key: "part-error-not-whole",
    },
    Said {
        text: "`{name}` must be one of the names",
        label_key: "part-error-not-name",
    },
    Said {
        text: "part.{} has no parameter `{extra}`",
        label_key: "part-error-extra-parameter",
    },
    Said {
        text: "`{}` is {text}; it must be one of {}",
        label_key: "part-error-choice",
    },
    Said {
        text: "`{}` is {n}; it must be from {min} to {max}",
        label_key: "part-error-range",
    },
    Said {
        text: "a mean diameter of {mean} mm is too small for {d} mm wire; make it at least {}",
        label_key: "part-error-spring-diameter",
    },
    Said {
        text: "a free length of {free} mm makes the coils touch; make it at least {:.1} mm",
        label_key: "part-error-spring-length",
    },
    Said {
        text: "rise, dwell and return add up to {}°; they must fit in 360°",
        label_key: "part-error-cam-angles",
    },
    Said {
        text: "the roller is larger than the cam's sharpest bend; use a smaller roller or a larger base circle",
        label_key: "part-error-cam-roller",
    },
    Said {
        text: "a bore of {bore} mm leaves no rim in a base circle of radius {base} mm",
        label_key: "part-error-cam-bore",
    },
    Said {
        text: "the wall around the {bore:.1} mm hole is thinner than 0.5 mm; make the boss wider",
        label_key: "part-error-boss-wall",
    },
    Said {
        text: "the draft leaves no top on the rib; make it thicker or lower",
        label_key: "part-error-rib-draft",
    },
    Said {
        text: "the hook takes most of the beam; make it longer or the lead-in steeper",
        label_key: "part-error-snap-hook",
    },
    Said {
        text: "{name} is not a plastic for a snap fit",
        label_key: "part-error-snap-plastic",
    },
    Said {
        text: "slots {slot} mm wide need a pitch of at least {} mm",
        label_key: "part-error-slot-pitch",
    },
    Said {
        text: "the margins leave no room for slots",
        label_key: "part-error-slot-room",
    },
    Said {
        text: "the case is smaller than its walls",
        label_key: "part-error-case-walls",
    },
    Said {
        text: "there is no section {name}",
        label_key: "part-error-no-section",
    },
    Said {
        text: "the pitch is not a number",
        label_key: "part-error-pitch-number",
    },
    Said {
        text: "a pitch of {pitch} mm is too coarse for {d} mm",
        label_key: "part-error-pitch-coarse",
    },
    Said {
        text: "a tube needs a path of two points",
        label_key: "part-error-tube-path",
    },
    Said {
        text: "two points of the path coincide",
        label_key: "part-error-path-coincide",
    },
    Said {
        text: "the path has no direction",
        label_key: "part-error-path-direction",
    },
    Said {
        text: "the path turns back on itself",
        label_key: "part-error-path-back",
    },
    Said {
        text: "the surface needs at least three points and two rings",
        label_key: "part-error-surface-small",
    },
];

/// The values that stand where the `{…}` of `template` are, if `message` is
/// that sentence.
fn matched<'a>(template: &str, message: &'a str) -> Option<Vec<&'a str>> {
    let mut literals = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        literals.push(&rest[..open]);
        rest = &rest[open + rest[open..].find('}')? + 1..];
    }
    literals.push(rest);
    let mut text = message.strip_prefix(literals.first()?)?;
    let mut values = Vec::new();
    for (i, literal) in literals.iter().enumerate().skip(1) {
        let at = if i + 1 == literals.len() {
            text.len().checked_sub(literal.len())?
        } else {
            text.find(literal)?
        };
        text.get(at..)?.strip_prefix(literal)?;
        values.push(text.get(..at)?);
        text = &text[at + literal.len()..];
    }
    (literals.len() > 1 || text.is_empty()).then_some(values)
}

/// `message` in the user's language; as it is when it is not one of the
/// library's.
pub(crate) fn explain(tr: &Localizer, part: Option<&Generator>, message: &str) -> String {
    let Some((key, values)) = SAID
        .iter()
        .find_map(|said| matched(said.text, message).map(|v| (said.label_key, v)))
    else {
        return message.to_owned();
    };
    // A parameter is named as the card names it.
    let named: Vec<String> = values
        .iter()
        .map(|v| {
            part.and_then(|g| g.param(v))
                .map_or_else(|| (*v).to_owned(), |p| tr.tr(p.label_key))
        })
        .collect();
    let args: Vec<(&str, &str)> = ["a", "b", "c", "d"]
        .into_iter()
        .zip(named.iter().map(String::as_str))
        .collect();
    tr.tr_args(key, &args)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The sentences the library's source refuses a part with.
    fn in_the_library() -> Vec<String> {
        let sources =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../shapeit-library/src");
        let mut found = Vec::new();
        for entry in std::fs::read_dir(sources).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|n| n == "tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap_or_default();
            for call in ["impossible(", "bad("] {
                for after in code.split(call).skip(1) {
                    let after = after.trim_start();
                    let after = after.strip_prefix("format!(").unwrap_or(after).trim_start();
                    let Some(literal) = after.strip_prefix('"') else {
                        continue;
                    };
                    let mut sentence = String::new();
                    let mut chars = literal.chars();
                    while let Some(c) = chars.next() {
                        match c {
                            '"' => break,
                            '\\' => {
                                let mut next = chars.next().unwrap_or(' ');
                                // A line carried on: the break and the
                                // indent are not part of the sentence.
                                while next.is_whitespace() {
                                    next = chars.next().unwrap_or('"');
                                }
                                if next != '"' {
                                    sentence.push(next);
                                }
                            }
                            c => sentence.push(c),
                        }
                    }
                    found.push(sentence);
                }
            }
        }
        found
    }

    #[test]
    fn every_refusal_of_the_library_is_said_in_russian() {
        let tr = Localizer::new(shapeit_i18n::Language::Russian);
        let library = in_the_library();
        assert!(library.len() > 40, "{}", library.len());
        for sentence in library {
            let said = explain(&tr, None, &sentence);
            assert_ne!(said, sentence, "no translation for {sentence:?}");
            assert!(!said.starts_with("part-error"), "no text for {sentence:?}");
        }
    }

    #[test]
    fn numbers_and_parameter_names_are_kept() {
        let tr = Localizer::new(shapeit_i18n::Language::Russian);
        let said = explain(
            &tr,
            None,
            "a bore of 55 mm leaves no rim; make it less than 52.3 mm",
        );
        assert!(said.contains("55") && said.contains("52.3"), "{said}");
        let chain = shapeit_library::generator("sprocket");
        let said = explain(&tr, chain, "`teeth` is 3; it must be from 9 to 150");
        assert!(!said.contains("teeth") && said.contains("150"), "{said}");
        assert_eq!(explain(&tr, None, "что-то своё"), "что-то своё");
    }
}
