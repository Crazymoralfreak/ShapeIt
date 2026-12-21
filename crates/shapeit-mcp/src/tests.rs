use super::*;

fn call(server: &mut Server, message: Value) -> Value {
    let line = server.handle_line(&message.to_string()).unwrap();
    assert!(!line.contains('\n'), "a message must be one line");
    serde_json::from_str(&line).unwrap()
}

fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    })
}

#[test]
fn discover_names_versions_and_tools() {
    let mut s = Server::new();
    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta": meta()}}),
    );
    assert_eq!(r["result"]["supportedVersions"][0], "2026-07-28");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert_eq!(
        r["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "shapeit"
    );
    assert_eq!(r["result"]["resultType"], "complete");
}

#[test]
fn old_clients_open_with_initialize() {
    let mut s = Server::new();
    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    // An unknown version gets the newest one with a handshake.
    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2024-01-01"}}),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    assert!(
        s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none()
    );
    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
    );
    assert!(!r["result"]["tools"].as_array().unwrap().is_empty());
}

#[test]
fn commands_tool_lists_the_registry() {
    let mut s = Server::new();
    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":"a","method":"tools/call","params":{"name":"commands","arguments":{},"_meta": meta()}}),
    );
    assert_eq!(r["id"], "a");
    let result = &r["result"];
    assert_eq!(result["isError"], false);
    let list = result["structuredContent"]["commands"].as_array().unwrap();
    assert_eq!(list.len(), COMMANDS.len());
    assert!(
        list.iter()
            .any(|c| c["name"] == "view.top" && c["label"] == "Top")
    );
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("view.frame (Show all)"));
    // The answer stays small: a quarter of its characters in tokens.
    assert!(r.to_string().len() / 4 < 1200, "{}", r.to_string().len());
}

#[test]
fn errors_have_codes() {
    let mut s = Server::new();
    let r: Value = serde_json::from_str(&s.handle_line("{nope").unwrap()).unwrap();
    assert_eq!(r["error"]["code"], code::PARSE_ERROR);
    assert_eq!(r["id"], Value::Null);

    let r = call(&mut s, json!({"jsonrpc":"2.0","id":1,"method":"nope"}));
    assert_eq!(r["error"]["code"], code::METHOD_NOT_FOUND);

    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"nope"}}),
    );
    assert_eq!(r["error"]["code"], code::INVALID_PARAMS);

    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":3,"method":"ping","params":{"_meta":{
            "io.modelcontextprotocol/protocolVersion":"1900-01-01"}}}),
    );
    assert_eq!(r["error"]["code"], code::UNSUPPORTED_VERSION);
    assert_eq!(r["error"]["data"]["requested"], "1900-01-01");

    let r = call(&mut s, json!({"id":4,"method":"ping"}));
    assert_eq!(r["error"]["code"], code::INVALID_REQUEST);
    assert!(s.handle_line("   ").is_none());
}

#[test]
fn serve_answers_line_by_line_until_input_ends() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n"
    );
    let mut out = Vec::new();
    serve(input.as_bytes(), &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains(r#""id":1"#));
    assert!(lines[1].contains(r#""commands""#));
}
