//! `shapeit mcp` from the outside: the built program in a portable folder,
//! driven over its standard streams like an AI client would.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;
use shapeit_testkit::{McpClient, McpError, PortableDir};

#[test]
fn an_agent_can_list_the_commands() {
    let dir = PortableDir::new().unwrap();
    let exe = dir.install(env!("CARGO_BIN_EXE_shapeit").as_ref()).unwrap();
    let mut client = McpClient::spawn(&exe, dir.path()).unwrap();

    let discover = client.request("server/discover", json!({})).unwrap();
    assert_eq!(discover["supportedVersions"][0], "2026-07-28");

    let tools = client.request("tools/list", json!({})).unwrap();
    assert!(
        tools["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "commands")
    );

    let result = client.call_tool("commands", json!({})).unwrap();
    assert_eq!(result["isError"], false);
    let window: Vec<&str> = result["structuredContent"]["window"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c.as_str())
        .collect();
    assert!(window.contains(&"view.frame"));
    let run: Vec<&str> = result["structuredContent"]["run"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert!(run.contains(&"model.subtract"));

    match client.call_tool("no-such-tool", json!({})) {
        Err(McpError::Rpc(code, _)) => assert_eq!(code, -32602),
        other => panic!("{other:?}"),
    }
    assert!(client.close().unwrap());
    // The server wrote nothing into its folder.
    let names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!names.contains(&"data".to_owned()), "{names:?}");
}

#[test]
fn an_agent_builds_a_part_in_a_file() {
    let dir = PortableDir::new().unwrap();
    let exe = dir.install(env!("CARGO_BIN_EXE_shapeit").as_ref()).unwrap();
    let mut client = McpClient::spawn(&exe, dir.path()).unwrap();
    let file = dir.path().join("Плита с отверстием.shapeit");
    let opened = client
        .call_tool(
            "open",
            json!({ "path": file.display().to_string(), "create": true }),
        )
        .unwrap();
    assert_eq!(opened["isError"], false, "{opened}");
    for (command, arguments) in [
        ("model.box", json!({ "size": [50, 30, 8] })),
        (
            "model.cylinder",
            json!({ "radius": 4, "height": 20, "at": [25, 15, -5] }),
        ),
        ("model.subtract", json!({ "target": "b1", "tools": ["b2"] })),
    ] {
        let r = client
            .call_tool("run", json!({ "command": command, "arguments": arguments }))
            .unwrap();
        assert_eq!(r["isError"], false, "{r}");
    }
    let body = client.call_tool("inspect", json!({ "id": "b1" })).unwrap();
    let volume = body["structuredContent"]["volume"].as_f64().unwrap();
    let exact = 50.0 * 30.0 * 8.0 - std::f64::consts::PI * 16.0 * 8.0;
    assert!(
        (volume - exact).abs() / exact < 0.002,
        "{volume} vs {exact}"
    );
    assert!(client.close().unwrap());
    assert!(file.is_file());
}
