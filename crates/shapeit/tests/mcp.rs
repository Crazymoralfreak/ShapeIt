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
    let names: Vec<&str> = result["structuredContent"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert!(names.contains(&"view.frame"));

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
