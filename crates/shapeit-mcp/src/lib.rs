//! The MCP server of ShapeIt: JSON-RPC 2.0, one message per line, over
//! stdin and stdout (`shapeit mcp`) or later over a local socket of the
//! open window.
//!
//! Both kinds of client are served: those of the current protocol, which
//! send the version with every request and may ask `server/discover`, and
//! older ones, which open with `initialize`.
//!
//! Answers are short on purpose (they end up in a model's context): ids,
//! names and one line of result, never meshes.

use std::io::{BufRead, Write};

use serde_json::{Value, json};
use shapeit_commands::COMMANDS;
use shapeit_i18n::{Language, Localizer};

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

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

/// A tool: its name, what it is for and its arguments.
struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    input_schema: fn() -> Value,
    call: fn(&Server, &Value) -> ToolResult,
}

/// What a tool returns: text for the model and the same as data.
pub struct ToolResult {
    pub text: String,
    pub data: Option<Value>,
    pub error: bool,
}

impl ToolResult {
    fn ok(text: String, data: Value) -> Self {
        Self {
            text,
            data: Some(data),
            error: false,
        }
    }

    /// An error the model can read and act on: a code and one sentence.
    pub fn error(code: &str, sentence: &str) -> Self {
        Self {
            text: format!("{code}: {sentence}"),
            data: Some(json!({ "error": code, "message": sentence })),
            error: true,
        }
    }
}

fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

const TOOLS: &[Tool] = &[Tool {
    name: "commands",
    title: "Commands",
    description: "Lists the commands of ShapeIt: name, label and shortcut. \
                  Nothing is run.",
    input_schema: no_arguments,
    call: Server::tool_commands,
}];

/// One MCP server; it keeps no state between requests except whether an
/// old-style client has opened with `initialize`.
pub struct Server {
    tr: Localizer,
    /// The version agreed by `initialize`, for clients that do not send
    /// it with every request.
    session_version: Option<String>,
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

impl Server {
    pub fn new() -> Self {
        Self {
            // Models read English best; labels stay stable across users.
            tr: Localizer::new(Language::English),
            session_version: None,
        }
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
                return Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": Self::server_info(),
                    "instructions": "ShapeIt CAD. Call `commands` to see what can be done.",
                }));
            }
            "server/discover" => {
                return Ok(json!({
                    "supportedVersions": SUPPORTED_VERSIONS,
                    "capabilities": { "tools": {} },
                    "instructions": "ShapeIt CAD. Call `commands` to see what can be done.",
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
                let result = (tool.call)(self, &arguments);
                let mut out = json!({
                    "content": [{ "type": "text", "text": result.text }],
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

    fn tool_commands(&self, _arguments: &Value) -> ToolResult {
        let mac = cfg!(target_os = "macos");
        let list: Vec<Value> = COMMANDS
            .iter()
            .map(|c| {
                json!({
                    "name": c.id.name(),
                    "label": self.tr.tr(c.label_key),
                    "shortcut": c.shortcut.map(|s| s.label(mac)),
                })
            })
            .collect();
        let text = COMMANDS
            .iter()
            .map(|c| format!("{} ({})", c.id.name(), self.tr.tr(c.label_key)))
            .collect::<Vec<_>>()
            .join(", ");
        ToolResult::ok(text, json!({ "commands": list }))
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
pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    let mut server = Server::new();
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
