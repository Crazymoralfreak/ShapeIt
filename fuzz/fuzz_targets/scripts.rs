//! Any text as a Rhai script (plan Д-15): parsed and run under tight
//! limits, it ends with a document or a reason, never a panic or a hang.
#![no_main]

use std::collections::BTreeMap;
use std::time::Duration;

use libfuzzer_sys::fuzz_target;
use shapeit_document::Document;
use shapeit_document::scripts::{self, Limits};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let text: String = text.chars().take(8192).collect();
    let _ = scripts::check(&text);
    let limits = Limits {
        operations: 50_000,
        time: Duration::from_millis(200),
    };
    let _ = scripts::run(&text, &BTreeMap::new(), Document::new(), limits, None);
});
