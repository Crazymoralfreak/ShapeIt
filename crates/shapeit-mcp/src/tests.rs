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
    let list = result["structuredContent"]["window"].as_array().unwrap();
    assert_eq!(list.len(), COMMANDS.len());
    assert!(list.iter().any(|c| c == "view.top"));
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("model.box(size at?)"), "{text}");
    let run = result["structuredContent"]["run"].as_array().unwrap();
    assert!(run.iter().any(|c| c["name"] == "model.union"));
    // The answer stays small: a quarter of its characters in tokens.
    assert!(r.to_string().len() / 4 < 1400, "{}", r.to_string().len());

    // Planes and axes have their own group.
    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":"b","method":"tools/call","params":{"name":"commands","arguments":{"group":"construction"},"_meta": meta()}}),
    );
    let run = r["result"]["structuredContent"]["run"].as_array().unwrap();
    assert_eq!(run.len(), 2);
    assert!(run.iter().any(|c| c["name"] == "model.plane"));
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
    serve(Server::new(), input.as_bytes(), &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains(r#""id":1"#));
    assert!(lines[1].contains(r#""commands""#));
}

/// Calls tool `name` and returns its result.
fn tool(s: &mut Server, name: &str, arguments: Value) -> Value {
    let r = call(
        s,
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments,"_meta": meta()}}),
    );
    r["result"].clone()
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

/// Phase 1 scenario: make primitives, cut, read the same file back, measure
/// a face, undo; every answer within its budget (characters / 4 = tokens).
#[test]
fn a_file_is_made_read_measured_and_undone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("деталь.shapeit");
    let mut s = Server::with_file(&path).unwrap();
    assert!(path.is_file(), "an empty document is made");

    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.box","arguments":{"size":[40,30,10]}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["created"], json!(["b1"]));
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.cylinder","arguments":{"radius":5,"height":30,"at":[20,15,-10]}}),
    );
    assert_eq!(r["structuredContent"]["created"], json!(["b2"]));
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.subtract","arguments":{"target":"b1","tools":["b2"]}}),
    );
    assert_eq!(r["structuredContent"]["changed"], json!(["b1"]), "{r}");
    assert_eq!(r["structuredContent"]["deleted"], json!(["b2"]));
    assert!(text(&r).contains("saved"));

    // The same file, read by a fresh server (the first still holds the
    // lock, so this one reads it read-only).
    let mut other = Server::with_file(&path).unwrap();
    let summary = tool(&mut other, "document_summary", json!({}));
    assert_eq!(summary["structuredContent"]["bodies"], 1);
    assert_eq!(summary["structuredContent"]["steps"], 3);
    assert_eq!(summary["structuredContent"]["read_only"], true);
    assert!(summary.to_string().len() / 4 < 400, "{summary}");

    let body = tool(&mut other, "inspect", json!({"id":"b1"}));
    let volume = body["structuredContent"]["volume"].as_f64().unwrap();
    let exact = 40.0 * 30.0 * 10.0 - std::f64::consts::PI * 25.0 * 10.0;
    assert!((volume - exact).abs() / exact < 0.005, "{volume}");
    assert_eq!(body["structuredContent"]["step"], "s3");

    // Faces: find the top (normal +z) and the bottom; they are 10 mm apart.
    let topology = tool(&mut other, "topology", json!({"body":"b1"}));
    let faces = topology["structuredContent"]["items"]
        .as_array()
        .unwrap()
        .clone();
    let mut top = None;
    let mut bottom = None;
    for f in &faces {
        let id = f[0].as_str().unwrap();
        let face = tool(&mut other, "inspect", json!({"id": id}));
        assert!(face.to_string().len() / 4 < 250, "{face}");
        let n = &face["structuredContent"]["normal"];
        if face["structuredContent"]["type"] == "plane" && n[2].as_f64().unwrap() > 0.99 {
            top = Some(id.to_owned());
        }
        if face["structuredContent"]["type"] == "plane" && n[2].as_f64().unwrap() < -0.99 {
            bottom = Some(id.to_owned());
        }
    }
    let m = tool(
        &mut other,
        "measure",
        json!({"a": top.unwrap(), "b": bottom.unwrap()}),
    );
    assert_eq!(m["structuredContent"]["angle"], 180.0, "{m}");
    assert_eq!(m["structuredContent"]["plane_distance"], 10.0);
    let p = tool(&mut other, "measure", json!({"a":[0,0,0], "b":[3,4,0]}));
    assert_eq!(p["structuredContent"]["distance"], 5.0);

    // The read-only reader cannot change it.
    let refused = tool(
        &mut other,
        "run",
        json!({"command":"model.sphere","arguments":{"radius":1}}),
    );
    assert_eq!(refused["isError"], true);
    assert_eq!(refused["structuredContent"]["error"], "read_only");

    // Undo brings the cylinder back, in the file too.
    let u = tool(&mut s, "undo", json!({}));
    assert!(text(&u).contains("undid subtract"), "{u}");
    let list = tool(&mut s, "list", json!({}));
    assert_eq!(list["structuredContent"]["total"], 2);
    drop(other);
    let mut again = Server::new();
    let opened = tool(
        &mut again,
        "open",
        json!({"path": path.display().to_string()}),
    );
    assert_eq!(opened["structuredContent"]["bodies"], 2, "{opened}");
}

#[test]
fn bad_runs_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("a.shapeit")).unwrap();
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.sphere","arguments":{"radius":5}}),
    );
    assert_eq!(r["isError"], false);
    for (args, code) in [
        (json!({"command":"model.nope"}), "unknown_command"),
        (
            json!({"command":"model.union","arguments":{"target":"b1","tools":["b7"]}}),
            "unknown_body",
        ),
        (
            json!({"command":"model.torus","arguments":{"major":1,"minor":2}}),
            "bad_argument",
        ),
    ] {
        let r = tool(&mut s, "run", args);
        assert_eq!(r["structuredContent"]["error"], code, "{r}");
    }
    // Two spheres apart have nothing in common: the step fails and is taken back.
    tool(
        &mut s,
        "run",
        json!({"command":"model.sphere","arguments":{"radius":1,"at":[50,0,0]}}),
    );
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.intersect","arguments":{"target":"b1","tools":["b2"]}}),
    );
    assert_eq!(r["isError"], true, "{r}");
    let summary = tool(&mut s, "document_summary", json!({}));
    assert_eq!(summary["structuredContent"]["steps"], 2);
    assert_eq!(summary["structuredContent"]["failed_steps"], json!([]));
    // No document: a reason and what to do.
    let mut empty = Server::new();
    let r = tool(&mut empty, "document_summary", json!({}));
    assert_eq!(r["structuredContent"]["error"], "no_document");
}

#[test]
fn the_view_image_is_a_png() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("a.shapeit")).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command":"model.box","arguments":{"size":[10,10,10]}}),
    );
    let r = tool(&mut s, "viewport_image", json!({"size": 64}));
    if r["isError"] == true {
        // Machines without any graphics adapter.
        assert_eq!(r["structuredContent"]["error"], "no_image");
        return;
    }
    let data = r["content"][1]["data"].as_str().unwrap();
    let png = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(r["content"][1]["mimeType"], "image/png");
}

/// Phase 9 scenario: a material gives a body its mass; the scene is
/// set; the viewer, AR files and a recording are written.
#[test]
fn materials_scene_and_showing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.shapeit");
    let mut s = Server::with_file(&file).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command":"model.box","arguments":{"size":[40,30,20]}}),
    );
    let list = tool(&mut s, "materials", json!({"group": "metal"}));
    let ids: Vec<&str> = list["structuredContent"]["materials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"aluminium"));
    assert!(!ids.contains(&"pla"));
    let r = tool(
        &mut s,
        "set_material",
        json!({"bodies": ["b1"], "material": "aluminium"}),
    );
    assert_eq!(
        r["structuredContent"]["bodies"][0]["material"]
            .as_str()
            .unwrap()
            .to_lowercase(),
        "aluminium"
    );
    let mass = r["structuredContent"]["bodies"][0]["mass_g"]
        .as_f64()
        .unwrap();
    assert!((mass - 64.8).abs() < 0.5, "{mass}");
    let r = tool(
        &mut s,
        "set_material",
        json!({"bodies": ["b1"], "material": "unobtainium"}),
    );
    assert_eq!(r["structuredContent"]["error"], "unknown_material");
    let r = tool(
        &mut s,
        "set_material",
        json!({"bodies": ["b1"], "colour": "red"}),
    );
    assert_eq!(r["structuredContent"]["error"], "bad_argument");
    let r = tool(
        &mut s,
        "scene",
        json!({"environment": "outdoor", "exposure": 1.5, "rotation": 400}),
    );
    assert_eq!(r["structuredContent"]["environment"], "outdoor");
    assert_eq!(r["structuredContent"]["rotation"], 40.0);
    // Saved with the file.
    let saved = shapeit_document::file::load(&file).unwrap();
    assert_eq!(saved.scene.environment, "outdoor");
    assert_eq!(saved.looks.values().next().unwrap().material, "aluminium");
    // The undo takes the scene back.
    tool(&mut s, "undo", json!({}));
    let r = tool(&mut s, "scene", json!({}));
    assert_eq!(r["structuredContent"]["environment"], "studio");

    let html = dir.path().join("part.html");
    let r = tool(
        &mut s,
        "export_viewer",
        json!({"path": html.to_str().unwrap(), "ar": true}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let text = std::fs::read_to_string(&html).unwrap();
    assert!(text.contains("\"usdz\":\"part.usdz\""));
    shapeit_showcase::usdz::check(&std::fs::read(dir.path().join("part.usdz")).unwrap()).unwrap();
    shapeit_showcase::glb::check(&std::fs::read(dir.path().join("part.glb")).unwrap()).unwrap();

    let gif = dir.path().join("turn.gif");
    let r = tool(
        &mut s,
        "record",
        json!({"path": gif.to_str().unwrap(), "width": 48, "height": 32, "fps": 4, "seconds": 0.5}),
    );
    if r["structuredContent"]["error"] != "record_failed" {
        assert_eq!(r["isError"], false, "{r}");
        assert_eq!(&std::fs::read(&gif).unwrap()[..3], b"GIF");
    }
    let r = tool(&mut s, "record", json!({"path": "x.mp4"}));
    assert_eq!(r["structuredContent"]["error"], "unknown_format");
}

/// Phase 1 scenario: a box's edges and vertices, measured.
#[test]
fn edges_and_vertices_are_named_and_measured() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("a.shapeit")).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command":"model.box","arguments":{"size":[40,30,10]}}),
    );
    let t = tool(&mut s, "topology", json!({"body":"b1","part":"edges"}));
    assert_eq!(t["structuredContent"]["faces"], 6, "{t}");
    assert_eq!(t["structuredContent"]["edges"], 12);
    assert_eq!(t["structuredContent"]["vertices"], 8);
    let mut lengths: Vec<f64> = t["structuredContent"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            assert_eq!(r[1], "line");
            r[2].as_f64().unwrap()
        })
        .collect();
    lengths.sort_by(f64::total_cmp);
    assert_eq!(
        lengths,
        [
            10.0, 10.0, 10.0, 10.0, 30.0, 30.0, 30.0, 30.0, 40.0, 40.0, 40.0, 40.0
        ]
    );

    // The long edges: parallel to each other, 40 mm, perpendicular to the
    // short ones.
    let id_of = |len: f64| -> Vec<String> {
        t["structuredContent"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r[2].as_f64() == Some(len))
            .map(|r| r[0].as_str().unwrap().to_owned())
            .collect()
    };
    let (long, short) = (id_of(40.0), id_of(10.0));
    let e = tool(&mut s, "inspect", json!({"id": long[0]}));
    assert_eq!(e["structuredContent"]["length"], 40.0, "{e}");
    assert!(e.to_string().len() / 4 < 250);
    let m = tool(&mut s, "measure", json!({"a": long[0], "b": long[1]}));
    assert_eq!(m["structuredContent"]["angle"], 0.0, "{m}");
    let m = tool(&mut s, "measure", json!({"a": long[0], "b": short[0]}));
    assert_eq!(m["structuredContent"]["angle"], 90.0, "{m}");
    // One part alone: its exact sizes, as the window labels it.
    let one = tool(&mut s, "measure", json!({"a": long[0]}));
    let length = one["structuredContent"]["measure"]["length"]
        .as_f64()
        .unwrap();
    assert!((length - 40.0).abs() < 1e-9, "{one}");
    assert_eq!(one["structuredContent"]["exact"], true);

    // The vertices are the box's corners; two opposite ones are its diagonal apart.
    let v = tool(&mut s, "topology", json!({"body":"b1","part":"vertices"}));
    let corners: Vec<String> = v["structuredContent"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[0].as_str().unwrap().to_owned())
        .collect();
    let mut farthest: f64 = 0.0;
    for a in &corners {
        for b in &corners {
            let m = tool(&mut s, "measure", json!({"a": a, "b": b}));
            farthest = farthest.max(m["structuredContent"]["distance"].as_f64().unwrap());
        }
    }
    let diagonal = (40.0f64 * 40.0 + 30.0 * 30.0 + 10.0 * 10.0).sqrt();
    assert!((farthest - diagonal).abs() < 0.001, "{farthest}");

    // Past the end: the range there is.
    let e = tool(&mut s, "inspect", json!({"id": "b1.e99"}));
    assert_eq!(e["structuredContent"]["error"], "unknown_edge");
    assert!(text(&e).contains("e0 to e11"), "{e}");
    // A cylinder's rim is a closed curve.
    tool(
        &mut s,
        "run",
        json!({"command":"model.cylinder","arguments":{"radius":5,"height":8,"at":[100,0,0]}}),
    );
    let t = tool(&mut s, "topology", json!({"body":"b2","part":"edges"}));
    let kinds: Vec<&str> = t["structuredContent"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[1].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"closed") || kinds.contains(&"curve"), "{t}");
}

fn window_state(document: shapeit_document::Document) -> WindowState {
    WindowState {
        name: "part.shapeit".into(),
        document,
        proposal: None,
        selection: vec!["b1".into(), "b1.f2".into()],
        read_only: false,
        accept_allowed: false,
    }
}

#[test]
fn with_a_window_run_goes_into_a_proposal_the_person_accepts() {
    let mut s = Server::new();
    call(
        &mut s,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"claude-desktop","title":"Claude Desktop","version":"1"}}}),
    );
    let mut document = shapeit_document::Document::new();
    document.push(shapeit_document::Operation::Primitive {
        primitive: shapeit_core::Primitive::Box {
            size: [20.0, 20.0, 10.0],
        },
        at: [0.0; 3],
    });
    s.sync_window(window_state(document.clone()));

    let selection = tool(&mut s, "selection", json!({}));
    assert_eq!(
        selection["structuredContent"]["selection"],
        json!(["b1", "b1.f2"])
    );

    let run = tool(
        &mut s,
        "run",
        json!({"command":"model.sphere","arguments":{"radius":3,"at":[10,10,10]}}),
    );
    assert_eq!(run["isError"], false, "{run}");
    let text = run["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("in the proposal"), "{text}");
    // The client sees its own change; the window gets the proposal.
    let list = tool(&mut s, "document_summary", json!({}));
    assert_eq!(list["structuredContent"]["bodies"], 2);
    let (proposal, outcome) = s.take_window_changes();
    let proposal = proposal.unwrap().unwrap();
    assert_eq!(proposal.summary(), "sphere");
    assert!(matches!(
        &proposal.author,
        shapeit_document::proposal::Author::External(n) if n == "Claude Desktop"
    ));
    assert_eq!(outcome, None);
    assert_eq!(s.take_window_changes(), (None, None));

    // The window shows it; the client reads it, and may not accept it.
    let mut state = window_state(document.clone());
    state.proposal = Some(proposal.clone());
    s.sync_window(state.clone());
    let p = tool(&mut s, "proposal", json!({}));
    let text = p["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("proposal from Claude Desktop: sphere"),
        "{text}"
    );
    assert!(
        p["structuredContent"]["volume"][1].as_f64().unwrap()
            > p["structuredContent"]["volume"][0].as_f64().unwrap()
    );
    let refused = tool(&mut s, "accept", json!({}));
    assert_eq!(refused["isError"], true);
    assert!(
        refused["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("accept_by_person")
    );

    // Once the person allows it, accept is passed to the window.
    state.accept_allowed = true;
    s.sync_window(state);
    let accepted = tool(&mut s, "accept", json!({}));
    assert_eq!(accepted["isError"], false, "{accepted}");
    assert_eq!(s.take_window_changes().1, Some(Outcome::Accept));
}

#[test]
fn with_a_window_undo_takes_back_the_proposal_and_failures_leave_nothing() {
    let mut s = Server::new();
    s.sync_window(window_state(shapeit_document::Document::new()));
    let failed = tool(
        &mut s,
        "run",
        json!({"command":"model.subtract","arguments":{"target":"b9","tools":["b8"]}}),
    );
    assert_eq!(failed["isError"], true);
    assert_eq!(s.take_window_changes(), (None, None));

    tool(
        &mut s,
        "run",
        json!({"command":"model.sphere","arguments":{"radius":3}}),
    );
    let undo = tool(&mut s, "undo", json!({}));
    assert!(
        undo["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("in the proposal")
    );
    // Undoing the only change closes the proposal.
    assert_eq!(s.take_window_changes(), (Some(None), None));
    let redo = tool(&mut s, "redo", json!({}));
    assert_eq!(redo["isError"], true);
    let none = tool(&mut s, "proposal", json!({}));
    assert_eq!(none["structuredContent"]["proposal"], Value::Null);
}

#[test]
fn a_server_without_files_opens_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made.shapeit");
    let mut server = Server::without_files();
    let reply = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": "open", "arguments": {"path": path, "create": true}}}),
    );
    assert_eq!(reply["result"]["isError"], true);
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("files_off")
    );
    assert!(!path.exists());
}

#[test]
fn sketches_are_drawn_on_faces_through_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("эскиз.shapeit")).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command":"model.box","arguments":{"size":[40,30,10]}}),
    );
    let r = tool(
        &mut s,
        "run",
        json!({"command":"sketch.new","arguments":{"face":"b1.f0"}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["step"], "s2");
    let r = tool(
        &mut s,
        "run",
        json!({"command":"sketch.circle","arguments":{"sketch":"s2","center":[5,5],"radius":"6/2"}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["status"], "under");
    assert_eq!(r["structuredContent"]["added"]["curves"], json!(["c2"]));
    assert!(text(&r).contains("added"), "{r}");
    let r = tool(
        &mut s,
        "run",
        json!({"command":"sketch.new","arguments":{"face":"b1.f99"}}),
    );
    assert_eq!(r["isError"], true);
    let listed = tool(&mut s, "commands", json!({}));
    assert!(text(&listed).contains("sketch.constrain"));
    let sketching = tool(&mut s, "commands", json!({"group": "sketch"}));
    assert!(
        text(&sketching).contains("sketch.constrain(sketch constraint)"),
        "{sketching}"
    );
    assert!(
        sketching.to_string().len() / 4 < 2500,
        "{}",
        sketching.to_string().len()
    );
    let summary = tool(&mut s, "document_summary", json!({}));
    assert_eq!(summary["structuredContent"]["steps"], 2, "{summary}");
    let seen = tool(&mut s, "inspect", json!({"id": "s2"}));
    assert_eq!(
        seen["structuredContent"]["state"]["regions"][0]["holes"], 0,
        "{seen}"
    );
    assert_eq!(
        seen["structuredContent"]["parameters"]["sketch"]["plane"]["source"]["face"],
        "b1.f0"
    );
    // Pulled out of the face, the circle joins the box.
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.extrude","arguments":{"sketch":"s2","distance":2}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["combine"], "join", "{r}");
    assert_eq!(r["structuredContent"]["changed"], json!(["b1"]), "{r}");
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.extrude","arguments":{"sketch":"s2","distance":2,"regions":[[90,90]]}}),
    );
    assert_eq!(r["isError"], true);
    assert!(text(&r).contains("no closed region"), "{r}");
}

#[test]
fn the_feature_group_describes_the_features() {
    let mut s = Server::new();
    let r = call(
        &mut s,
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"commands","arguments":{"group":"feature"},"_meta": meta()}}),
    );
    let run = r["result"]["structuredContent"]["run"].as_array().unwrap();
    for name in [
        "model.extrude",
        "model.fillet",
        "model.shell",
        "model.mirror",
        "model.pattern_circular",
    ] {
        assert!(run.iter().any(|c| c["name"] == name), "{name}");
    }
    assert!(!run.iter().any(|c| c["name"] == "model.box"));
}

#[test]
fn standard_parts_are_listed_with_their_sizes_and_made_through_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("детали.shapeit")).unwrap();
    let listed = tool(&mut s, "commands", json!({"group": "part"}));
    assert_eq!(listed["isError"], false, "{listed}");
    let run = listed["structuredContent"]["run"].as_array().unwrap();
    let bolt = run
        .iter()
        .find(|c| c["name"] == "part.bolt_socket")
        .unwrap();
    let size = bolt["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a.as_str().unwrap().starts_with("size "))
        .unwrap();
    assert!(size.as_str().unwrap().contains("M8|M10"), "{size}");
    assert!(
        listed.to_string().len() / 4 < 8000,
        "{}",
        listed.to_string().len()
    );
    let r = tool(
        &mut s,
        "run",
        json!({"command":"part.bolt_socket","arguments":{"size":"M8","length":25}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let r = tool(
        &mut s,
        "run",
        json!({"command":"part.bolt_socket","arguments":{"size":"M7"}}),
    );
    assert_eq!(r["isError"], true, "{r}");
    let summary = tool(&mut s, "document_summary", json!({}));
    assert_eq!(summary["structuredContent"]["bodies"], 1, "{summary}");
    let seen = tool(&mut s, "inspect", json!({"id": "s1"}));
    let calc = &seen["structuredContent"]["state"]["calculation"];
    assert!(
        calc.as_array()
            .unwrap()
            .iter()
            .any(|o| o["name"] == "stress_area"),
        "{seen}"
    );
    // A frame on a sketch in space, with its cut list.
    tool(
        &mut s,
        "run",
        json!({"command":"sketch.new","arguments":{"plane":"space"}}),
    );
    tool(
        &mut s,
        "run",
        json!({"command":"sketch.polyline","arguments":{"sketch":"s2","points":[[0,0,0],[300,0,0],[300,0,300]]}}),
    );
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.frame","arguments":{"sketch":"s2","section":"al_2020"}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let seen = tool(&mut s, "inspect", json!({"id": "s3"}));
    let cuts = seen["structuredContent"]["state"]["cut_list"]
        .as_array()
        .unwrap();
    assert_eq!(cuts.len(), 2, "{seen}");
    assert_eq!(cuts[0]["end_cuts_deg"], json!([0.0, 45.0]));
}

#[test]
fn the_users_blanks_are_listed_and_put_in_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("blanks");
    shapeit_document::blanks::set_folder(Some(folder.clone()));
    let mut source = shapeit_document::Document::new();
    source.set_variable("side", "20", None).unwrap();
    let c = shapeit_document::commands::command(
        &source,
        "model.box",
        &json!({"size": ["side", "side", "side"]}),
    )
    .unwrap();
    shapeit_document::commands::apply(&mut source, c);
    let info = shapeit_document::blanks::BlankInfo {
        name: "Cube".into(),
        description: "A cube".into(),
        params: vec![shapeit_document::blanks::BlankParam {
            variable: "side".into(),
            kind: shapeit_document::blanks::ParamKind::Length,
            min: Some(5.0),
            max: None,
        }],
    };
    shapeit_document::blanks::save_in(&folder, &source, info).unwrap();

    let mut s = Server::with_file(&dir.path().join("uses.shapeit")).unwrap();
    let listed = tool(&mut s, "commands", json!({"group": "part"}));
    let text = listed["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Cube(side=20)"), "{text}");
    assert_eq!(
        listed["structuredContent"]["blanks"][0]["params"][0]["min"],
        5.0
    );
    let r = tool(
        &mut s,
        "run",
        json!({"command": "model.blank", "arguments": {"name": "cube", "params": {"side": 30}}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let summary = tool(&mut s, "document_summary", json!({}));
    assert_eq!(summary["structuredContent"]["bodies"], 1, "{summary}");
    // Below its least it is refused with the reason.
    let r = tool(
        &mut s,
        "run",
        json!({"command": "model.blank", "arguments": {"name": "Cube", "params": {"side": 1}}}),
    );
    assert_eq!(r["isError"], true, "{r}");
    assert!(r.to_string().contains("at least 5"), "{r}");
}

/// A sheet metal part made through `run`, unfolded, saved as DXF and laid
/// out on stock.
#[test]
fn a_sheet_part_is_unfolded_and_nested() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheet.shapeit");
    let mut s = Server::with_file(&path).unwrap();
    for (command, arguments) in [
        ("sketch.new", json!({"plane": "xy"})),
        (
            "sketch.rectangle",
            json!({"sketch": "s1", "corner": [0, 0], "opposite": [100, 60]}),
        ),
        ("sheet.base", json!({"sketch": "s1", "thickness": 2})),
        (
            "sheet.flange",
            json!({"body": "b2", "at": [50, 0, 0], "length": 25}),
        ),
        (
            "sheet.flange",
            json!({"body": "b2", "at": [50, 60, 0], "length": 25, "down": true}),
        ),
    ] {
        let r = tool(
            &mut s,
            "run",
            json!({"command": command, "arguments": arguments}),
        );
        assert_eq!(r["isError"], false, "{command}: {r}");
    }
    let dxf = dir.path().join("flat.dxf");
    let r = tool(
        &mut s,
        "flat_pattern",
        json!({"body": "b2", "path": dxf.to_string_lossy()}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let bends = r["structuredContent"]["bends"].as_array().unwrap();
    assert_eq!(bends.len(), 2);
    assert_eq!(bends[1]["up"], false);
    assert!(dxf.is_file());
    let r = tool(
        &mut s,
        "nesting",
        json!({"parts": [{"body": "b2", "count": 12}], "width": 500, "height": 300}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert!(r["structuredContent"]["sheets"].as_u64().unwrap() >= 2);
    let r = tool(&mut s, "flat_pattern", json!({"body": "b9"}));
    assert_eq!(r["isError"], true);
}

#[test]
fn printing_is_analysed_filled_moulded_and_exported() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("a.shapeit")).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command":"model.box","arguments":{"size":[20,20,20]}}),
    );
    let r = tool(&mut s, "print_analysis", json!({"body": "b1"}));
    assert_eq!(r["isError"], false, "{r}");
    assert!(r["structuredContent"]["mass_g"].as_f64().unwrap() > 1.0);
    assert!(
        !r["structuredContent"]["orientations"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let r = tool(&mut s, "print_analysis", json!({"body": "b9"}));
    assert_eq!(r["structuredContent"]["error"], "unknown_body");

    let r = tool(
        &mut s,
        "set_material",
        json!({"bodies": ["b1"], "extruder": 2, "print": "part"}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let r = tool(&mut s, "make_mold", json!({"body": "b1"}));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(
        r["structuredContent"]["bodies"].as_array().unwrap().len(),
        2
    );
    for slicer in ["orca", "prusa"] {
        let path = dir.path().join(format!("{slicer}.3mf"));
        let r = tool(
            &mut s,
            "export_slicer",
            json!({"path": path.to_str().unwrap(), "slicer": slicer}),
        );
        assert_eq!(r["structuredContent"]["bodies"], 2, "{r}");
        assert!(std::fs::read(&path).unwrap().starts_with(b"PK"));
    }
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.lattice","arguments":{"body":"b2","pattern":"honeycomb","cell":10,"thickness":1.2}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let r = tool(
        &mut s,
        "run",
        json!({"command":"model.lattice","arguments":{"body":"b2","pattern":"chainmail"}}),
    );
    assert_eq!(r["isError"], true, "{r}");
}

#[test]
fn a_drawing_is_written_in_three_formats_and_kept_with_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("a.shapeit")).unwrap();
    let path = dir.path().join("a.pdf");
    let r = tool(&mut s, "drawing", json!({"path": path.to_str().unwrap()}));
    assert_eq!(r["isError"], true, "nothing to draw: {r}");
    tool(
        &mut s,
        "run",
        json!({"command":"model.box","arguments":{"size":[60,40,10]}}),
    );
    for name in ["a.pdf", "a.dxf", "a.svg"] {
        let path = dir.path().join(name);
        let r = tool(
            &mut s,
            "drawing",
            json!({"path": path.to_str().unwrap(), "title": {"name": "Plate"}}),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert!(std::fs::metadata(&path).unwrap().len() > 500, "{name}");
        let findings = r["structuredContent"]["findings"].as_array().unwrap();
        assert!(!findings.iter().any(|f| f["code"] == "name"), "{r}");
        assert!(findings.iter().any(|f| f["code"] == "author"), "{r}");
    }
    let r = tool(&mut s, "drawing", json!({"path": "a.png"}));
    assert_eq!(r["isError"], true, "{r}");
    let r = tool(
        &mut s,
        "drawing",
        json!({"path": path.to_str().unwrap(), "format": "B5"}),
    );
    assert_eq!(r["isError"], true, "{r}");
    // The settings are kept: the next drawing is on the same sheet.
    tool(
        &mut s,
        "drawing",
        json!({"path": path.to_str().unwrap(), "format": "A2"}),
    );
    tool(&mut s, "drawing", json!({"path": path.to_str().unwrap()}));
    let pdf = std::fs::read(&path).unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("/MediaBox [0 0 1683.78 1190.55]"));
}

/// A plate of 80 × 50 × 5 with two ⌀10 holes, as a DXF.
const PLATE_DXF: &str = "0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n80\n21\n0\n0\nLINE\n10\n80\n20\n0\n11\n80\n21\n50\n0\nLINE\n10\n80\n20\n50\n11\n0\n21\n50\n0\nLINE\n10\n0\n20\n50\n11\n0\n21\n0\n0\nCIRCLE\n10\n15\n20\n25\n40\n5\n0\nCIRCLE\n10\n65\n20\n25\n40\n5\n0\nTEXT\n10\n40\n20\n-8\n1\n80\n0\nTEXT\n10\n-8\n20\n25\n1\n50\n0\nTEXT\n10\n70\n20\n40\n1\n2x%%c10\n0\nTEXT\n10\n40\n20\n-20\n1\ns5\n0\nENDSEC\n0\nEOF\n";

#[test]
fn a_part_is_proposed_and_then_made_from_a_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let drawing = dir.path().join("plate.dxf");
    std::fs::write(&drawing, PLATE_DXF).unwrap();
    let mut s = Server::with_file(&dir.path().join("a.shapeit")).unwrap();
    let path = drawing.to_str().unwrap();
    let r = tool(&mut s, "from_drawing", json!({"path": path}));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["kind"], "extruded");
    assert!(
        r["structuredContent"]["bodies"].is_null(),
        "nothing is written"
    );
    let r = tool(
        &mut s,
        "from_drawing",
        json!({"path": path, "create": true}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["steps"], 4, "{r}");
    assert_eq!(
        r["structuredContent"]["bodies"].as_array().unwrap().len(),
        1
    );
    let r = tool(&mut s, "from_drawing", json!({"path": "none.dxf"}));
    assert_eq!(r["isError"], true, "{r}");
}

#[test]
fn an_assembly_is_mated_listed_and_written_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("a.shapeit")).unwrap();
    for args in [
        json!({"command": "model.box", "arguments": {"size": [40, 40, 10]}}),
        json!({"command": "model.box", "arguments": {"size": [10, 10, 10], "at": [30, 0, 0]}}),
        json!({"command": "assembly.mate", "arguments": {"bodies": ["b2"], "mates": [
            {"kind": "coincident", "at": [35, 5, 0], "to": "b1", "to_at": [20, 20, 10]}
        ]}}),
    ] {
        let r = tool(&mut s, "run", args);
        assert_eq!(r["isError"], false, "{r}");
    }
    let sheet = dir.path().join("steps.pdf");
    let r = tool(&mut s, "assembly", json!({"path": sheet.to_str().unwrap()}));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(r["structuredContent"]["bill"].as_array().unwrap().len(), 2);
    assert_eq!(
        r["structuredContent"]["closer_than_1mm"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "{r}"
    );
    assert!(std::fs::read(&sheet).unwrap().starts_with(b"%PDF"));
    let r = tool(&mut s, "assembly", json!({"path": sheet.to_str().unwrap()}));
    assert_eq!(r["isError"], true, "not written over");
    // A mate that cannot hold is refused and leaves no step.
    let r = tool(
        &mut s,
        "run",
        json!({"command": "assembly.mate", "arguments": {"bodies": ["b2"], "mates": [
            {"kind": "concentric", "at": [20, 20, 20], "to": "b1", "to_at": [20, 20, 10]}
        ]}}),
    );
    assert_eq!(r["isError"], true, "{r}");
}

#[test]
fn a_house_is_built_drawn_and_written_to_ifc() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("house.shapeit")).unwrap();
    let listed = tool(&mut s, "commands", json!({"group": "building"}));
    assert!(listed.to_string().contains("bim.window"), "{listed}");
    let run = |s: &mut Server, command: &str, arguments: Value| {
        tool(
            s,
            "run",
            json!({"command": command, "arguments": arguments}),
        )
    };
    run(
        &mut s,
        "bim.wall",
        json!({"from": [0, 0, 0], "to": [5000, 0, 0]}),
    );
    run(&mut s, "bim.door", json!({"wall": "b1", "offset": 600}));
    run(
        &mut s,
        "bim.wall",
        json!({"from": [0, 0, 2900], "to": [5000, 0, 2900]}),
    );
    let plan = dir.path().join("plan.svg");
    let drawn = tool(&mut s, "drawing", json!({"path": plan, "floor": 2}));
    assert_eq!(drawn["isError"], false, "{drawn}");
    assert!(std::fs::read_to_string(&plan).unwrap().contains("<svg"));
    let ifc = dir.path().join("house.ifc");
    tool(&mut s, "export", json!({"path": ifc}));
    let text = std::fs::read_to_string(&ifc).unwrap();
    assert_eq!(text.matches("IFCWALL(").count(), 2);
    assert_eq!(text.matches("IFCDOOR(").count(), 1);
    assert_eq!(text.matches("IFCBUILDINGSTOREY(").count(), 2);
}

#[test]
fn a_plate_is_machined_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("plate.shapeit")).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command": "model.box", "arguments": {"size": [30, 20, 6]}}),
    );
    let wrong = tool(&mut s, "machining", json!({"job": {"speed": 1}}));
    assert_eq!(wrong["isError"], true, "{wrong}");
    let program = dir.path().join("plate.nc");
    let made = tool(
        &mut s,
        "machining",
        json!({"path": program, "job": {"post": "linuxcnc", "operations": [{"kind": "contour", "tool": 1, "tabs": 2}]}}),
    );
    assert_eq!(made["isError"], false, "{made}");
    assert_eq!(made["structuredContent"]["gouged_mm3"], 0.0);
    let program = std::fs::read_to_string(&program).unwrap();
    assert!(
        program.contains("T1 M6") && program.ends_with("M2\n"),
        "{program}"
    );
    // The job is kept with the document.
    let card = dir.path().join("card.csv");
    tool(&mut s, "machining", json!({"path": card}));
    let card = std::fs::read_to_string(&card).unwrap();
    assert!(card.contains("перемычками"), "{card}");
}

#[test]
fn a_smooth_body_is_shaped_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("handle.shapeit")).unwrap();
    let listed = tool(&mut s, "commands", json!({"group": "smooth"}));
    assert!(listed.to_string().contains("subd.extrude"), "{listed}");
    let run = |s: &mut Server, command: &str, arguments: Value| {
        let made = tool(
            s,
            "run",
            json!({"command": command, "arguments": arguments}),
        );
        assert_eq!(made["isError"], false, "{made}");
    };
    run(&mut s, "subd.new", json!({"size": [30, 30, 30]}));
    run(
        &mut s,
        "subd.extrude",
        json!({"body": "b1", "at": [15, 15, 30], "distance": 12}),
    );
    run(
        &mut s,
        "subd.crease",
        json!({"body": "b1", "at": [15, 15, 40]}),
    );
    let listed = tool(&mut s, "list", json!({}));
    let text = listed.to_string();
    assert!(text.contains("b1") && !text.contains("b2"), "{text}");
}

#[test]
fn a_bar_is_checked_and_lightened_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("bar.shapeit")).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command": "model.box", "arguments": {"size": [30, 5, 15]}}),
    );
    let unheld = tool(&mut s, "strength", json!({}));
    assert_eq!(unheld["isError"], true, "{unheld}");
    let end = |x: f64| json!({"min": [x, -1, -1], "max": [x, 6, 16]});
    let study = json!({
        "cell": 1.5, "iterations": 12, "fraction": 0.5,
        "fixed": [end(0.0)], "loads": [{"at": end(30.0), "force": [0, 0, -50]}],
    });
    let checked = tool(&mut s, "strength", json!({"study": study}));
    assert_eq!(checked["isError"], false, "{checked}");
    let deflection = checked["structuredContent"]["deflection_mm"]
        .as_f64()
        .unwrap();
    assert!(deflection > 0.0 && deflection < 1.0, "{deflection}");
    let deck = dir.path().join("bar.inp");
    let lighter = tool(&mut s, "strength", json!({"optimise": true, "path": deck}));
    assert_eq!(lighter["isError"], false, "{lighter}");
    assert!(std::fs::read_to_string(&deck).unwrap().contains("*ELEMENT"));
    let listed = tool(&mut s, "list", json!({})).to_string();
    assert!(listed.contains("b2"), "{listed}");
}

#[test]
fn a_drawing_gets_dimensions_marks_and_a_flat_pattern() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::with_file(&dir.path().join("part.shapeit")).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command": "model.box", "arguments": {"size": [40, 20, 10]}}),
    );
    let path = dir.path().join("part.svg");
    let made = tool(
        &mut s,
        "drawing",
        json!({
            "path": path,
            "standard": "asme",
            "dims": [{"a": [0, 0, 0], "b": [40, 0, 10], "tolerance": "H7"}],
            "marks": [
                {"at": [10, 0, 10], "kind": "thread", "size": "M6"},
                {"at": [20, 0, 10], "kind": "weld", "leg": 4, "around": true},
                {"at": [30, 0, 10], "kind": "roughness", "ra": 1.6},
                {"at": [0, 0, 0], "kind": "datum", "letter": "A"},
                {"at": [40, 0, 0], "kind": "tolerance", "form": "position", "value": 0.1, "datum": "A"}
            ],
            "details": [{"at": [0, 0, 0], "radius": 4, "scale": 5}],
        }),
    );
    assert_eq!(made["isError"], false, "{made}");
    let svg = std::fs::read_to_string(&path).unwrap();
    assert!(svg.len() > 2000, "{}", svg.len());
    let wrong = tool(
        &mut s,
        "drawing",
        json!({"path": path, "marks": [{"kind": "paint"}]}),
    );
    assert_eq!(wrong["isError"], true, "{wrong}");

    // A sheet part beside the block, so the sheet has a pattern to show.
    for (command, arguments) in [
        ("sketch.new", json!({"plane": "xy"})),
        (
            "sketch.rectangle",
            json!({"sketch": "s2", "corner": [0, 60], "opposite": [60, 100]}),
        ),
        ("sheet.base", json!({"sketch": "s2", "thickness": 2})),
    ] {
        let made = tool(
            &mut s,
            "run",
            json!({"command": command, "arguments": arguments}),
        );
        assert_eq!(made["isError"], false, "{command}: {made}");
    }
    let flat = tool(
        &mut s,
        "drawing",
        json!({"path": path, "standard": "iso", "flat_pattern": true}),
    );
    assert_eq!(flat["isError"], false, "{flat}");
    let with = std::fs::read_to_string(&path).unwrap();
    tool(
        &mut s,
        "drawing",
        json!({"path": path, "flat_pattern": false}),
    );
    let without = std::fs::read_to_string(&path).unwrap();
    assert!(with.len() > without.len(), "no flat pattern was drawn");

    // The annotations travel into the three-dimensional viewer.
    let page = dir.path().join("part.html");
    let made = tool(&mut s, "export_viewer", json!({"path": page}));
    assert_eq!(made["isError"], false, "{made}");
    let page = std::fs::read_to_string(&page).unwrap();
    assert!(
        page.contains("\"M6\"") && page.contains("Ra 1.6"),
        "no annotations"
    );
}

#[test]
fn a_screw_goes_into_a_hole_and_parts_come_from_another_file() {
    let dir = tempfile::tempdir().unwrap();
    let plate = dir.path().join("plate.shapeit");
    let mut s = Server::with_file(&plate).unwrap();
    tool(
        &mut s,
        "run",
        json!({"command": "model.box", "arguments": {"size": [40, 40, 10]}}),
    );
    let made = tool(
        &mut s,
        "run",
        json!({"command": "model.hole", "arguments": {"body": "b1", "at": [20, 20, 10], "diameter": 6.6}}),
    );
    assert_eq!(made["isError"], false, "{made}");
    let screw = tool(
        &mut s,
        "fastener",
        json!({"body": "b1", "at": [23.3, 20, 9], "head": "hex"}),
    );
    assert_eq!(screw["isError"], false, "{screw}");
    assert_eq!(screw["structuredContent"]["size"], "M6");
    let not_a_hole = tool(&mut s, "fastener", json!({"body": "b1", "at": [0, 0, 5]}));
    assert_eq!(not_a_hole["isError"], true, "{not_a_hole}");

    let mut other = Server::with_file(&dir.path().join("frame.shapeit")).unwrap();
    let inserted = tool(&mut other, "import_file", json!({"path": plate}));
    assert_eq!(inserted["isError"], false, "{inserted}");
    assert_eq!(
        inserted["structuredContent"]["bodies"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "{inserted}"
    );
}
