//! The MCP server of ShapeIt: JSON-RPC 2.0, one message per line, over
//! stdin and stdout (`shapeit mcp`), on a file or relayed to an open
//! window (see [`live`]).
//!
//! Both kinds of client are served: those of the current protocol, which
//! send the version with every request and may ask `server/discover`, and
//! older ones, which open with `initialize`.
//!
//! Answers are short on purpose (they end up in a model's context): ids,
//! names and one line of result, never meshes.

use std::io::{BufRead, Write};
use std::path::Path;

mod assembly;
pub mod diff;
mod drawing;
pub mod files;
mod from_drawing;
pub mod live;
mod machining;
mod make;
mod session;
mod show;
mod strength;
mod tools;

pub use session::{Outcome, WindowState};

use serde_json::{Value, json};
use shapeit_commands::COMMANDS;

/// Protocol versions this server speaks, newest first. The first one has
/// no handshake; the others open with `initialize`.
pub const SUPPORTED_VERSIONS: [&str; 3] = ["2026-07-28", "2025-11-25", "2025-06-18"];

/// JSON-RPC and MCP error codes.
pub mod code {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const UNSUPPORTED_VERSION: i64 = -32022;
}

const INSTRUCTIONS: &str = "ShapeIt CAD. `open` a .shapeit file (or start with one), \
    read it with `document_summary`, `list`, `inspect`, `measure`; change it with `run` \
    (commands lists them) and `undo`. Ids: bodies b<n>, faces b<n>.f<k>, steps s<n>; mm. \
    Connected to an open window, `run` adds to a proposal the person accepts or \
    rejects there; `proposal` shows it.";

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

/// A tool: its name, what it is for and its arguments.
struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    input_schema: fn() -> Value,
    call: fn(&mut Server, &Value) -> ToolResult,
}

/// What a tool returns: text for the model and the same as data.
pub struct ToolResult {
    pub text: String,
    pub data: Option<Value>,
    pub error: bool,
    /// A PNG, base64.
    pub image: Option<String>,
}

impl ToolResult {
    pub(crate) fn ok(text: String, data: Value) -> Self {
        Self {
            text,
            data: Some(data),
            error: false,
            image: None,
        }
    }

    /// An error the model can read and act on: a code and one sentence.
    pub fn error(code: &str, sentence: &str) -> Self {
        Self {
            text: format!("{code}: {sentence}"),
            data: Some(json!({ "error": code, "message": sentence })),
            error: true,
            image: None,
        }
    }
}

fn commands_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "group": { "type": "string", "enum": ["model", "feature", "sketch", "construction", "variables", "part", "sheet", "building", "smooth"], "description": "Default model: primitives and booleans, with the others by name. part: standard parts (screws, nuts, bearings, gears, pulleys, springs, profiles, plastic features) with their sizes and the choices each size takes, model.frame (profile bars along a sketch in space) and model.blank with the blanks the user saved. feature: extrude, revolve, fillet, shell, mirror, pattern. sketch: the sketch commands. construction: planes and axes (d<n>) to sketch on. variables: var.* (numbers elsewhere may then be expressions) and req.* (requirements the model must pass). sheet: sheet metal (sheet.base from a sketch, flange, hem, fold, cut); the flat_pattern and nesting tools unfold and lay it out. building: bim.wall, bim.door, bim.window, bim.slab, bim.roof, bim.stair; drawing {floor} draws a floor plan, export to .ifc writes IFC4. smooth: subd.new and edits of its cage, a face named by a point near it." }
        },
        "additionalProperties": false
    })
}

fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "commands",
        title: "Commands",
        description: "Lists the commands: those `run` takes, with their arguments, and \
                      those of the window; `group` feature or sketch describes those commands. \
                      Nothing is run.",
        input_schema: commands_schema,
        call: Server::tool_commands,
    },
    Tool {
        name: "open",
        title: "Open a document",
        description: "Opens a .shapeit file to work on without a window; `create` makes \
                      an empty one. Changes are written to the file at once.",
        input_schema: tools::open_schema,
        call: Server::tool_open,
    },
    Tool {
        name: "import_file",
        title: "Import a file",
        description: "Brings the bodies of a STEP or mesh file (STL, 3MF, OBJ, glTF, PLY) \
                      into the open document as steps, a point cloud (PLY, E57) as a scan, \
                      or the parts of another .shapeit. \
                      Meshes are repaired and their planes and cylinders recognised.",
        input_schema: tools::import_schema,
        call: Server::tool_import,
    },
    Tool {
        name: "export",
        title: "Export",
        description: "Writes the shown bodies of the open document as STEP, STL, 3MF, OBJ, \
                      GLB or PLY, or its sketches as DXF or SVG; the extension of `path` \
                      chooses. The document is not changed.",
        input_schema: tools::export_schema,
        call: Server::tool_export,
    },
    Tool {
        name: "compare_files",
        title: "Compare files",
        description: "Compares two files, or a file and the open document, body by body: \
                      same, moved, changed (faces new, changed and gone), added or removed.",
        input_schema: tools::compare_schema,
        call: Server::tool_compare,
    },
    Tool {
        name: "flat_pattern",
        title: "Flat pattern",
        description: "The flat pattern of a sheet metal body: size, bend table (angle, \
                      radius, up or down, length, allowance), cuts, walls that overlap and \
                      broken bending rules; with `path` it is also saved as DXF (outline, \
                      cuts and bend lines on layers, 1:1 mm) or SVG.",
        input_schema: tools::flat_schema,
        call: Server::tool_flat,
    },
    Tool {
        name: "nesting",
        title: "Nesting",
        description: "Lays the flat patterns of sheet metal bodies out on stock sheets: \
                      how many sheets, usage, where each part goes; with `path` the layout \
                      is saved as DXF, a layer per sheet.",
        input_schema: tools::nesting_schema,
        call: Server::tool_nesting,
    },
    Tool {
        name: "document_summary",
        title: "Document summary",
        description: "Units, bodies, steps, failed steps and selection of the open \
                      document. No coordinates.",
        input_schema: no_arguments,
        call: Server::tool_summary,
    },
    Tool {
        name: "list",
        title: "List",
        description: "Bodies or steps, a page at a time: id, name, type.",
        input_schema: tools::list_schema,
        call: Server::tool_list,
    },
    Tool {
        name: "inspect",
        title: "Inspect",
        description: "One body, face or step: type, the step that made it, size, area \
                      or volume, and characteristic points (centre, box corners).",
        input_schema: tools::inspect_schema,
        call: Server::tool_inspect,
    },
    Tool {
        name: "topology",
        title: "Topology",
        description: "The faces of one body with their type and area.",
        input_schema: tools::topology_schema,
        call: Server::tool_topology,
    },
    Tool {
        name: "measure",
        title: "Measure",
        description: "Distance, and angle between flat faces, between two ids or points; \
                      with `a` alone, a face's, edge's or vertex's exact sizes (length, radius, \
                      area, perimeter, kind of surface).",
        input_schema: tools::measure_schema,
        call: Server::tool_measure,
    },
    Tool {
        name: "selection",
        title: "Selection",
        description: "What is selected in the window, each with a short summary.",
        input_schema: no_arguments,
        call: Server::tool_selection,
    },
    Tool {
        name: "run",
        title: "Run a command",
        description: "Runs one command of `commands` (run list) as one step. Answers \
                      with the bodies made, changed and used up.",
        input_schema: tools::run_schema,
        call: Server::tool_run,
    },
    Tool {
        name: "undo",
        title: "Undo",
        description: "Takes back the last step.",
        input_schema: no_arguments,
        call: Server::tool_undo,
    },
    Tool {
        name: "redo",
        title: "Redo",
        description: "Puts back the step undo took back.",
        input_schema: no_arguments,
        call: Server::tool_redo,
    },
    Tool {
        name: "proposal",
        title: "Proposal",
        description: "The open proposal of the window: who made it, its changes, how \
                      volume and size change, whether it is out of date.",
        input_schema: no_arguments,
        call: Server::tool_proposal,
    },
    Tool {
        name: "accept",
        title: "Accept the proposal",
        description: "Makes the proposal part of the document, one step of undo. Only \
                      if the person allowed clients to accept in Settings.",
        input_schema: no_arguments,
        call: Server::tool_accept,
    },
    Tool {
        name: "reject",
        title: "Reject the proposal",
        description: "Drops the proposal; the document stays as it is.",
        input_schema: no_arguments,
        call: Server::tool_reject,
    },
    Tool {
        name: "viewport_image",
        title: "View image",
        description: "A picture of the bodies, 256 px unless `size` asks for more \
                      (up to 1280). Only when needed: it is large.",
        input_schema: show::image_schema,
        call: Server::tool_viewport_image,
    },
    Tool {
        name: "materials",
        title: "Materials",
        description: "Lists the materials a body can have: the library, the person's own \
                      and the document's, with colour, density and price. Nothing changes.",
        input_schema: show::materials_schema,
        call: Server::tool_materials,
    },
    Tool {
        name: "fastener",
        title: "Put a screw in a hole",
        description: "Puts a metric screw of the size that fits a round hole into it, \
                      with the mates that seat it (concentric and head on the face).",
        input_schema: tools::fastener_schema,
        call: Server::tool_fastener,
    },
    Tool {
        name: "set_material",
        title: "Set the material",
        description: "Gives bodies a material from `materials` and, if asked, a colour over \
                      it; mass and cost follow from the material's density and price. Not a \
                      step of the history; undo takes it back.",
        input_schema: show::set_material_schema,
        call: Server::tool_set_material,
    },
    Tool {
        name: "scene",
        title: "Scene",
        description: "Reads or sets the lighting of the realistic view: environment, \
                      exposure and its turn round Z.",
        input_schema: show::scene_schema,
        call: Server::tool_scene,
    },
    Tool {
        name: "save_image",
        title: "Save a picture",
        description: "Writes a PNG of the shown bodies, realistic unless asked otherwise, \
                      up to 8192 px a side, with a see-through background if asked.",
        input_schema: show::save_image_schema,
        call: Server::tool_save_image,
    },
    Tool {
        name: "record",
        title: "Record",
        description: "Writes a GIF or WebM video of the camera going round the model, or of \
                      the model built step by step.",
        input_schema: show::record_schema,
        call: Server::tool_record,
    },
    Tool {
        name: "export_viewer",
        title: "Export a viewer",
        description: "Writes one HTML file that shows the model in any browser offline: \
                      turn, measure, cut, explode; with `ar`, AR files beside it.",
        input_schema: show::viewer_schema,
        call: Server::tool_export_viewer,
    },
    Tool {
        name: "export_ar",
        title: "Export for AR",
        description: "Writes a USDZ for iPhone and iPad and a GLB for Android, the part at \
                      its real size.",
        input_schema: show::ar_schema,
        call: Server::tool_export_ar,
    },
    Tool {
        name: "print_analysis",
        title: "Printing analysis",
        description: "For a body: the best ways to stand it on the bed (to turn it use \
                      the rotate command), and its print mass, cost and time. Nothing \
                      changes.",
        input_schema: make::analysis_schema,
        call: Server::tool_print_analysis,
    },
    Tool {
        name: "make_mold",
        title: "Make a mould",
        description: "Adds the two halves of a casting mould of a body as new bodies and \
                      hides the body.",
        input_schema: make::mold_schema,
        call: Server::tool_make_mold,
    },
    Tool {
        name: "export_slicer",
        title: "Export for a slicer",
        description: "Writes a 3MF for PrusaSlicer or OrcaSlicer with each body's extruder \
                      and modifier role (set them with set_material). Sending to a printer \
                      is done by the person in the window.",
        input_schema: make::slicer_schema,
        call: Server::tool_export_slicer,
    },
    Tool {
        name: "drawing",
        title: "Draw a sheet",
        description: "Writes the drawing of the model (views, hidden lines, dimensions, \
                      title block) as PDF, DXF or SVG and keeps its settings in the \
                      document. Returns the remarks of the ЕСКД check.",
        input_schema: drawing::drawing_schema,
        call: Server::tool_drawing,
    },
    Tool {
        name: "machining",
        title: "Machine the part",
        description: "2.5D milling of the model: toolpaths, simulation, G-code \
                      (GRBL, LinuxCNC, Mach3, Marlin laser) and the route card \
                      (ГОСТ 3.1118). Nothing is sent to a machine.",
        input_schema: machining::machining_schema,
        call: Server::tool_machining,
    },
    Tool {
        name: "strength",
        title: "Strength and optimisation",
        description: "Deflection and stress of a body under loads on cubic cells; \
                      with optimise: true makes a lighter shape as a new body; \
                      writes a CalculiX deck.",
        input_schema: strength::strength_schema,
        call: Server::tool_strength,
    },
    Tool {
        name: "from_drawing",
        title: "Part from a drawing",
        description: "Reads a DXF or vector PDF drawing of one part and says what it \
                      read and assumed; with create: true writes the history that \
                      builds the part.",
        input_schema: from_drawing::from_drawing_schema,
        call: Server::tool_from_drawing,
    },
    Tool {
        name: "assembly",
        title: "Assembly",
        description: "Bill of materials and parts closer than 1 mm; path: writes \
                      .csv/.xlsx (bill) or .pdf (instruction). assembly.mate kinds: \
                      coincident, concentric, parallel, perpendicular, tangent, \
                      distance, angle.",
        input_schema: assembly::assembly_schema,
        call: Server::tool_assembly,
    },
];

/// One MCP server; it keeps no state between requests except whether an
/// old-style client has opened with `initialize`.
pub struct Server {
    /// The version agreed by `initialize`, for clients that do not send
    /// it with every request.
    session_version: Option<String>,
    /// The document: a file, or an open window's.
    session: Option<session::Session>,
    /// The client's own name, from `initialize`.
    client: Option<String>,
    /// The chat of the window, not an outside client.
    chat: bool,
    /// `open` may read and write files; off for fuzzing.
    files: bool,
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

impl Server {
    pub fn new() -> Self {
        Self {
            session_version: None,
            session: None,
            client: None,
            chat: false,
            files: true,
        }
    }

    /// A server whose `open` refuses: nothing it is sent touches a file.
    pub fn without_files() -> Self {
        Self {
            files: false,
            ..Self::new()
        }
    }

    /// The server the window's own chat calls tools of: its proposals are
    /// the chat's.
    pub fn for_chat() -> Self {
        Self {
            chat: true,
            ..Self::new()
        }
    }

    /// The tools the chat may call, as name, description and JSON schema of
    /// the arguments. Opening files, accepting, rejecting and pictures are
    /// the person's.
    pub fn chat_tools() -> Vec<(&'static str, &'static str, Value)> {
        TOOLS
            .iter()
            .filter(|t| {
                !matches!(
                    t.name,
                    "open"
                        | "accept"
                        | "reject"
                        | "viewport_image"
                        | "redo"
                        | "import_file"
                        | "export"
                        | "compare_files"
                        | "save_image"
                        | "record"
                        | "export_viewer"
                        | "export_ar"
                )
            })
            .map(|t| (t.name, t.description, (t.input_schema)()))
            .collect()
    }

    /// Calls tool `name` as `tools/call` would; returns its text and
    /// whether it failed.
    pub fn call_tool(&mut self, name: &str, arguments: &Value) -> (String, bool) {
        let Some(tool) = TOOLS.iter().find(|t| t.name == name) else {
            return (format!("unknown_tool: there is no tool \"{name}\""), true);
        };
        let result = (tool.call)(self, arguments);
        (result.text, result.error)
    }

    /// Who the client says it is, for the proposals it makes.
    pub fn client_name(&self) -> String {
        self.client
            .clone()
            .unwrap_or_else(|| "an MCP client".into())
    }

    /// Works on the document of an open window, as it is now.
    pub fn sync_window(&mut self, state: WindowState) {
        let author = if self.chat {
            shapeit_document::proposal::Author::Chat
        } else {
            shapeit_document::proposal::Author::External(self.client_name())
        };
        match &mut self.session {
            Some(session) if session.window.is_some() => session.sync(state, author),
            _ => self.session = Some(session::Session::for_window(state, author)),
        }
    }

    /// What the client did to the window's proposal since the last call:
    /// the proposal as it is now (if changed), and an accept or reject.
    pub fn take_window_changes(
        &mut self,
    ) -> (
        Option<Option<shapeit_document::proposal::Proposal>>,
        Option<Outcome>,
    ) {
        let Some(window) = self.session.as_mut().and_then(|s| s.window.as_mut()) else {
            return (None, None);
        };
        let proposal =
            std::mem::take(&mut window.proposal_changed).then(|| window.state.proposal.clone());
        (proposal, window.outcome.take())
    }

    /// A server with `file` open, as `shapeit mcp <file>` starts it.
    pub fn with_file(file: &Path) -> Result<Self, String> {
        let mut server = Self::new();
        let opened =
            server.tool_open(&json!({ "path": file.display().to_string(), "create": true }));
        if opened.error {
            return Err(opened.text);
        }
        Ok(server)
    }

    fn server_info() -> Value {
        json!({ "name": "shapeit", "title": "ShapeIt", "version": env!("CARGO_PKG_VERSION") })
    }

    /// Handles one line; returns the line to answer with, if any
    /// (notifications get no answer).
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                return Some(error_response(
                    &Value::Null,
                    code::PARSE_ERROR,
                    &format!("not JSON: {e}"),
                    None,
                ));
            }
        };
        self.handle(&message).map(|v| v.to_string())
    }

    /// Handles one message.
    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        let (Some(method), true) = (method, message.get("jsonrpc") == Some(&json!("2.0"))) else {
            // A response from the client, or rubbish: only requests with an
            // id get an answer.
            return id.map(|id| {
                error_response_value(
                    &id,
                    code::INVALID_REQUEST,
                    "not a JSON-RPC 2.0 request",
                    None,
                )
            });
        };
        let params = message.get("params").cloned().unwrap_or(json!({}));
        let Some(id) = id else {
            // Notifications: `notifications/initialized`, cancellations.
            return None;
        };
        Some(match self.request(method, &params) {
            Ok(mut result) => {
                if let Some(obj) = result.as_object_mut() {
                    obj.entry("resultType").or_insert(json!("complete"));
                    obj.insert(
                        "_meta".into(),
                        json!({ SERVER_INFO_KEY: Self::server_info() }),
                    );
                }
                json!({ "jsonrpc": "2.0", "id": id, "result": result })
            }
            Err((code, message, data)) => error_response_value(&id, code, &message, data),
        })
    }

    fn request(
        &mut self,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        match method {
            "initialize" => {
                let requested = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                // The handshake belongs to the older versions.
                let version = if SUPPORTED_VERSIONS[1..].contains(&requested) {
                    requested
                } else {
                    SUPPORTED_VERSIONS[1]
                };
                self.session_version = Some(version.to_owned());
                self.client = params
                    .get("clientInfo")
                    .and_then(|c| c.get("title").or_else(|| c.get("name")))
                    .and_then(Value::as_str)
                    .map(|n| n.chars().take(60).collect());
                return Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": Self::server_info(),
                    "instructions": INSTRUCTIONS,
                }));
            }
            "server/discover" => {
                return Ok(json!({
                    "supportedVersions": SUPPORTED_VERSIONS,
                    "capabilities": { "tools": {} },
                    "instructions": INSTRUCTIONS,
                }));
            }
            _ => {}
        }
        self.check_version(params)?;
        match method {
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": TOOLS.iter().map(|t| json!({
                    "name": t.name,
                    "title": t.title,
                    "description": t.description,
                    "inputSchema": (t.input_schema)(),
                })).collect::<Vec<_>>()
            })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
                let Some(tool) = TOOLS.iter().find(|t| t.name == name) else {
                    return Err((
                        code::INVALID_PARAMS,
                        format!("unknown tool \"{name}\"; tools/list names the tools"),
                        None,
                    ));
                };
                let call = tool.call;
                let result = call(self, &arguments);
                let mut content = vec![json!({ "type": "text", "text": result.text })];
                if let Some(png) = result.image {
                    content.push(json!({ "type": "image", "data": png, "mimeType": "image/png" }));
                }
                let mut out = json!({
                    "content": content,
                    "isError": result.error,
                });
                if let (Some(data), Some(obj)) = (result.data, out.as_object_mut()) {
                    obj.insert("structuredContent".into(), data);
                }
                Ok(out)
            }
            other => Err((
                code::METHOD_NOT_FOUND,
                format!("method \"{other}\" is not supported"),
                None,
            )),
        }
    }

    /// Requests of the current protocol carry their version; an older
    /// client has agreed one with `initialize`, or sends none at all.
    fn check_version(&self, params: &Value) -> Result<(), (i64, String, Option<Value>)> {
        let requested = params
            .get("_meta")
            .and_then(|m| m.get(VERSION_KEY))
            .and_then(Value::as_str);
        match requested {
            Some(v) if !SUPPORTED_VERSIONS.contains(&v) => Err((
                code::UNSUPPORTED_VERSION,
                "Unsupported protocol version".into(),
                Some(json!({ "supported": SUPPORTED_VERSIONS, "requested": v })),
            )),
            _ => Ok(()),
        }
    }

    fn tool_commands(&mut self, arguments: &Value) -> ToolResult {
        let group = match arguments.get("group").and_then(Value::as_str) {
            None => "model",
            Some(
                g @ ("model" | "sketch" | "feature" | "construction" | "variables" | "part"
                | "sheet" | "building" | "smooth"),
            ) => g,
            Some(other) => {
                return ToolResult::error(
                    "bad_argument",
                    &format!(
                        "group is model, feature, sketch, construction, variables, part, sheet, building or smooth, not {other}"
                    ),
                );
            }
        };
        let in_group = |s: &&shapeit_document::commands::Spec| {
            let of = if s.name.starts_with("sketch.") {
                "sketch"
            } else if s.name.starts_with("var.")
                || s.name.starts_with("req.")
                || s.name.starts_with("variant.")
            {
                "variables"
            } else if is_library(s.name) {
                "part"
            } else if s.name.starts_with("sheet.") {
                "sheet"
            } else if s.name.starts_with("bim.") {
                "building"
            } else if s.name.starts_with("subd.") {
                "smooth"
            } else if s.name == "model.plane" || s.name == "model.axis" {
                "construction"
            } else if shapeit_document::features::is_feature(s.name) {
                "feature"
            } else {
                "model"
            };
            of == group
        };
        // Short on purpose: argument as "name type unit = default".
        let run: Vec<Value> = shapeit_document::commands::specs()
            .filter(in_group)
            .map(|s| {
                let args: Vec<String> = s
                    .args
                    .iter()
                    .map(|a| {
                        let mut text = format!("{} {}", a.name, a.kind);
                        if !a.unit.is_empty() {
                            text.push(' ');
                            text.push_str(a.unit);
                        }
                        if let Some(default) = a.default {
                            text.push_str(" = ");
                            text.push_str(default);
                        }
                        if let Some(options) = shapeit_document::parts::choices(s.name, a.name) {
                            text.push_str(" one of ");
                            text.push_str(&options.join("|"));
                        }
                        text
                    })
                    .collect();
                json!({ "name": s.name, "summary": s.summary, "arguments": args })
            })
            .collect();
        // Parts are many; outside their group they are named once.
        let mut others: Vec<&str> = shapeit_document::commands::specs()
            .filter(|s| {
                !in_group(s)
                    && !is_library(s.name)
                    && !s.name.starts_with("sheet.")
                    && !s.name.starts_with("bim.")
                    && !s.name.starts_with("subd.")
            })
            .map(|s| s.name)
            .collect();
        for (name, hint) in [
            ("sheet", "sheet.*"),
            ("building", "bim.*"),
            ("smooth", "subd.* (groups by name)"),
        ] {
            if group != name {
                others.push(hint);
            }
        }
        if group != "part" {
            others.push("part.*, model.frame, model.blank (group part)");
        }
        let run_text = shapeit_document::commands::specs()
            .filter(in_group)
            .map(|s| {
                let args = s
                    .args
                    .iter()
                    .map(|a| match a.default {
                        Some(_) => format!("{}?", a.name),
                        None => a.name.to_owned(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("{}({args})", s.name)
            })
            .collect::<Vec<_>>()
            .join(", ");
        let window: Vec<&str> = COMMANDS.iter().map(|c| c.id.name()).collect();
        // The user's blanks, with their parameters, for model.blank.
        let blanks: Vec<Value> = if group == "part" {
            shapeit_document::blanks::list()
                .into_iter()
                .map(|f| {
                    let (known, _) = shapeit_document::variables::values(&f.document);
                    let params: Vec<Value> = f
                        .info
                        .params
                        .iter()
                        .map(|p| {
                            json!({
                                "name": p.variable,
                                "kind": p.kind,
                                "value": known.get(&p.variable),
                                "min": p.min,
                                "max": p.max,
                            })
                        })
                        .collect();
                    json!({ "name": f.info.name, "description": f.info.description, "params": params })
                })
                .collect()
        } else {
            Vec::new()
        };
        let blanks_text = if group != "part" {
            String::new()
        } else if blanks.is_empty() {
            " The user has saved no blanks.".to_owned()
        } else {
            let names: Vec<String> = blanks
                .iter()
                .map(|b| {
                    let params: Vec<String> = b["params"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|p| {
                            let value = p["value"]
                                .as_f64()
                                .map(|v| ((v * 1e6).round() / 1e6).to_string())
                                .unwrap_or_default();
                            format!("{}={value}", p["name"].as_str().unwrap_or(""))
                        })
                        .collect();
                    format!("{}({})", b["name"].as_str().unwrap_or(""), params.join(" "))
                })
                .collect();
            format!(" Blanks of the user for model.blank: {}.", names.join(", "))
        };
        ToolResult::ok(
            format!(
                "run takes: {run_text}. Arguments with ? may be left out; structuredContent.run has types and units.{blanks_text} Also: {}{}. The window has {} more commands (structuredContent.window), not for run.",
                others.join(" "),
                " (`commands` with a group describes them)",
                window.len()
            ),
            json!({ "run": run, "window": window, "blanks": blanks }),
        )
    }
}

fn error_response_value(id: &Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({ "code": code, "message": message });
    if let (Some(data), Some(obj)) = (data, error.as_object_mut()) {
        obj.insert("data".into(), data);
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

fn error_response(id: &Value, code: i64, message: &str, data: Option<Value>) -> String {
    error_response_value(id, code, message, data).to_string()
}

/// Serves MCP on `input` and `output` until the input ends. Reading blocks:
/// an idle server does no work.
pub fn serve(server: Server, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    let mut server = server;
    for line in input.lines() {
        let line = line?;
        if let Some(answer) = server.handle_line(&line) {
            output.write_all(answer.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests;

/// Commands of the library: standard parts, frames and the user's blanks.
fn is_library(name: &str) -> bool {
    shapeit_document::parts::is_part_command(name)
        || name == shapeit_document::parts::FRAME
        || name == shapeit_document::blanks::BLANK
        || name == shapeit_document::scripts::SCRIPT
}
