//! Helpers for ShapeIt's tests: a ShapeIt in a throwaway portable folder,
//! an MCP client that drives `shapeit mcp`, and image comparison for
//! viewport frames.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

/// A portable copy's folder: settings and data stay inside it and vanish
/// with it.
pub struct PortableDir {
    dir: tempfile::TempDir,
}

impl PortableDir {
    /// A new empty folder marked portable; the name has Cyrillic letters
    /// and a space, as user folders often do.
    pub fn new() -> std::io::Result<Self> {
        let dir = tempfile::Builder::new().prefix("Тест ShapeIt ").tempdir()?;
        std::fs::write(dir.path().join("portable"), "")?;
        Ok(Self { dir })
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Copies `exe` into the folder and returns the copy's path.
    pub fn install(&self, exe: &Path) -> std::io::Result<PathBuf> {
        let name = exe.file_name().unwrap_or_default();
        let target = self.dir.path().join(name);
        std::fs::copy(exe, &target)?;
        Ok(target)
    }
}

/// Runs `start` again while Linux says the program is busy. Tests run in
/// parallel threads: a thread that forks while another still writes its
/// copy of the program hands the open file to its child until that child
/// runs, and starting the copy then fails with "Text file busy" (ETXTBSY).
pub fn retry_busy<T>(mut start: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut tries = 0;
    loop {
        match start() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 50 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(20 * tries));
            }
            other => return other,
        }
    }
}

/// What went wrong talking to `shapeit mcp`.
#[derive(Debug)]
pub enum McpError {
    Io(std::io::Error),
    Closed,
    Json(serde_json::Error),
    /// A JSON-RPC error answer: code and message.
    Rpc(i64, String),
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            McpError::Io(e) => write!(f, "i/o: {e}"),
            McpError::Closed => write!(f, "the server closed its output"),
            McpError::Json(e) => write!(f, "not JSON: {e}"),
            McpError::Rpc(code, message) => write!(f, "error {code}: {message}"),
        }
    }
}

impl std::error::Error for McpError {}

impl From<std::io::Error> for McpError {
    fn from(e: std::io::Error) -> Self {
        McpError::Io(e)
    }
}

impl From<serde_json::Error> for McpError {
    fn from(e: serde_json::Error) -> Self {
        McpError::Json(e)
    }
}

/// The protocol version the client speaks.
pub const PROTOCOL_VERSION: &str = "2026-07-28";

/// A client of `shapeit mcp` over its standard streams.
pub struct McpClient {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    /// Starts `exe mcp` with `dir` as its working folder.
    pub fn spawn(exe: &Path, dir: &Path) -> Result<Self, McpError> {
        let mut child = retry_busy(|| {
            Command::new(exe)
                .arg("mcp")
                .current_dir(dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
        })?;
        let input = child.stdin.take().ok_or(McpError::Closed)?;
        let output = BufReader::new(child.stdout.take().ok_or(McpError::Closed)?);
        Ok(Self {
            child,
            input,
            output,
            next_id: 1,
        })
    }

    /// Sends one request with the protocol fields every request carries,
    /// and returns its `result`.
    pub fn request(&mut self, method: &str, mut params: Value) -> Result<Value, McpError> {
        let id = self.next_id;
        self.next_id += 1;
        if let Some(obj) = params.as_object_mut() {
            obj.insert(
                "_meta".into(),
                json!({
                    "io.modelcontextprotocol/protocolVersion": PROTOCOL_VERSION,
                    "io.modelcontextprotocol/clientCapabilities": {},
                    "io.modelcontextprotocol/clientInfo": { "name": "shapeit-testkit", "version": "1" },
                }),
            );
        }
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        writeln!(self.input, "{message}")?;
        self.input.flush()?;
        let mut line = String::new();
        if self.output.read_line(&mut line)? == 0 {
            return Err(McpError::Closed);
        }
        let answer: Value = serde_json::from_str(&line)?;
        if let Some(error) = answer.get("error") {
            return Err(McpError::Rpc(
                error
                    .get("code")
                    .and_then(Value::as_i64)
                    .unwrap_or_default(),
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            ));
        }
        Ok(answer.get("result").cloned().unwrap_or(Value::Null))
    }

    /// Calls a tool and returns its whole result.
    pub fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value, McpError> {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    /// Closes the server's input and waits for it to end; returns whether
    /// it ended cleanly.
    pub fn close(mut self) -> Result<bool, McpError> {
        drop(self.input);
        Ok(self.child.wait()?.success())
    }
}

/// The share of pixels of two RGBA images of equal size whose channels
/// differ by more than `tolerance`; 1.0 when the sizes differ.
pub fn image_difference(a: &[u8], b: &[u8], tolerance: u8) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let differing = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(p, q)| {
            p.iter()
                .zip(q.iter())
                .any(|(x, y)| x.abs_diff(*y) > tolerance)
        })
        .count();
    differing as f64 / (a.len() / 4) as f64
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn portable_dir_is_marked() {
        let dir = PortableDir::new().unwrap();
        assert!(dir.path().join("portable").is_file());
        assert!(dir.path().to_string_lossy().contains("Тест"));
    }

    #[test]
    fn image_difference_counts_pixels() {
        let a = [10, 10, 10, 255, 20, 20, 20, 255];
        let b = [12, 10, 10, 255, 90, 20, 20, 255];
        assert_eq!(image_difference(&a, &b, 5), 0.5);
        assert_eq!(image_difference(&a, &a, 0), 0.0);
        assert_eq!(image_difference(&a, &b[..4], 0), 1.0);
    }
}
