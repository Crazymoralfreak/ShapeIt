//! The MCP server's JSON-RPC: lines from a client, without files, alone or
//! on a window's document. Whatever comes in, the server answers or stays
//! silent and does not panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let mut server = shapeit_mcp::Server::without_files();
    if mode & 1 == 1 {
        server.sync_window(shapeit_mcp::WindowState {
            name: "fuzz.shapeit".into(),
            document: shapeit_document::Document::new(),
            proposal: None,
            selection: vec!["b1".into()],
            read_only: mode & 2 == 2,
            accept_allowed: mode & 4 == 4,
        });
    }
    for line in String::from_utf8_lossy(rest).lines().take(64) {
        let _ = server.handle_line(line);
    }
});
