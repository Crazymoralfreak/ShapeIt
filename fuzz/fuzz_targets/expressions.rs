//! Any text as an expression of variables (plan phase 5): a value or a
//! reason, never a panic or a hang. Then the same text as a variable of a
//! document, with others that may refer to it.
#![no_main]

use libfuzzer_sys::fuzz_target;
use shapeit_document::Document;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let text: String = text.chars().take(4096).collect();
    let lookup = |name: &str| match name {
        "a" => Some(2.0),
        "wall" => Some(1.5),
        _ => None,
    };
    let _ = shapeit_numbers::evaluate(&text, &lookup);
    let mut d = Document::new();
    let _ = d.set_variable("a", "2", None);
    let _ = d.set_variable("b", &text, None);
    let _ = d.set_variable("c", "b*2+a", None);
    let _ = d.set_variable("a", &text, None);
});
