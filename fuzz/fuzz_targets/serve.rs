//! `shapeit serve`: messages from the browser and the head of an HTTP
//! request. They become egui input or are refused, and never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use shapeit_serve_protocol::{Guard, Inputs, get_target, header};

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut inputs = Inputs::default();
    inputs.set_bounds(std::collections::HashMap::from([(
        "1".to_owned(),
        egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 20.0)),
    )]));
    for line in text.lines().take(256) {
        inputs.text(line);
    }
    while inputs.has_pending() {
        let _ = inputs.next_frame();
    }
    let _ = inputs.size.pixels();

    let guard = Guard {
        port: 4000,
        secret: "0123456789abcdef".into(),
    };
    if let Some((path, query)) = get_target(&text) {
        let _ = (path, guard.secret_ok(query));
    }
    let _ = guard.host_ok(header(&text, "host"));
    let _ = guard.origin_ok(header(&text, "origin"));
});
