//! MCP clients of the open window: `shapeit mcp` started by Claude Desktop,
//! Cursor and the like connects here and works on the window's document.
//!
//! The window listens on `127.0.0.1` only (see `shapeit_mcp::live`). Each
//! connection has a thread and its own MCP server; it answers from a copy
//! of the window's state, so the kernel never runs on the window's thread
//! and the window never waits for a client. What a client changes goes
//! into the proposal, which the window takes from a channel and shows.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use eframe::egui;
use shapeit_document::commands::{Part, body_id};
use shapeit_document::proposal::Proposal;
use shapeit_mcp::live::{self, SessionFile};
use shapeit_mcp::{Outcome, Server, WindowState};

use crate::document::Workspace;

/// What a client asks of the window.
#[derive(Debug)]
pub enum Event {
    /// The proposal as the client left it: `None` once it took back all.
    Proposal(Option<Box<Proposal>>),
    Outcome(Outcome),
}

pub struct Bridge {
    shared: Arc<Mutex<WindowState>>,
    sender: mpsc::Sender<Event>,
    events: mpsc::Receiver<Event>,
    /// Set by the first frame, so other threads can wake the window.
    ctx: Arc<OnceLock<egui::Context>>,
    /// The session file while the window listens.
    session_file: Option<PathBuf>,
}

impl Default for Bridge {
    fn default() -> Self {
        Self::new()
    }
}

impl Bridge {
    /// The window's state for clients, without listening yet.
    pub fn new() -> Self {
        let (sender, events) = mpsc::channel();
        Self {
            shared: Arc::new(Mutex::new(WindowState {
                name: String::new(),
                document: shapeit_document::Document::new(),
                proposal: None,
                selection: Vec::new(),
                read_only: false,
                accept_allowed: false,
            })),
            sender,
            events,
            ctx: Arc::new(OnceLock::new()),
            session_file: None,
        }
    }

    /// Starts listening and writes the session file under `data`.
    pub fn listen(&mut self, data: &std::path::Path) -> std::io::Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let secret = live::new_secret()?;
        let session_file = live::write_session(
            &live::sessions_dir(data),
            &SessionFile {
                pid: std::process::id(),
                port,
                secret: secret.clone(),
                document: String::new(),
            },
        )?;
        let link = self.link();
        std::thread::Builder::new()
            .name("shapeit-mcp-listen".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (link, secret) = (link.clone(), secret.clone());
                    let _ = std::thread::Builder::new()
                        .name("shapeit-mcp-client".into())
                        .spawn(move || serve_client(stream, &secret, &link));
                }
            })?;
        self.session_file = Some(session_file);
        Ok(())
    }

    fn link(&self) -> Link {
        Link {
            shared: self.shared.clone(),
            sender: self.sender.clone(),
            ctx: self.ctx.clone(),
        }
    }

    /// The tools of the window's own chat.
    pub fn chat_host(&self) -> ChatHost {
        ChatHost {
            server: Server::for_chat(),
            link: self.link(),
        }
    }

    /// Shares the window's state with the clients; cheap when nothing
    /// changed.
    pub fn publish(&self, ctx: &egui::Context, workspace: &Workspace, accept_allowed: bool) {
        let _ = self.ctx.set(ctx.clone());
        let Ok(mut state) = self.shared.lock() else {
            return;
        };
        let document = workspace.document();
        if state.document != *document {
            state.document = document.clone();
        }
        if state.proposal != workspace.proposal {
            state.proposal = workspace.proposal.clone();
        }
        let selection = selection_ids(workspace);
        if state.selection != selection {
            state.selection = selection;
        }
        state.name = workspace.name().unwrap_or_else(|| "untitled".into());
        state.read_only = workspace.read_only;
        state.accept_allowed = accept_allowed;
    }

    /// What clients asked since the last frame.
    pub fn take_events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(file) = &self.session_file {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// What a client's thread needs of the window.
#[derive(Clone)]
struct Link {
    shared: Arc<Mutex<WindowState>>,
    sender: mpsc::Sender<Event>,
    ctx: Arc<OnceLock<egui::Context>>,
}

impl Link {
    /// Runs `work` on `server` with the window's state as it is now, then
    /// hands what it changed to the window.
    fn exchange<T>(&self, server: &mut Server, work: impl FnOnce(&mut Server) -> T) -> Option<T> {
        let snapshot = self.shared.lock().ok()?.clone();
        server.sync_window(snapshot);
        let out = work(server);
        let (proposal, outcome) = server.take_window_changes();
        let mut changed = false;
        if let Some(proposal) = proposal {
            // Later requests, of this client or another, see it at once.
            if let Ok(mut s) = self.shared.lock() {
                s.proposal = proposal.clone();
            }
            changed |= self
                .sender
                .send(Event::Proposal(proposal.map(Box::new)))
                .is_ok();
        }
        if let Some(outcome) = outcome {
            changed |= self.sender.send(Event::Outcome(outcome)).is_ok();
        }
        if changed && let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
        Some(out)
    }
}

/// The chat's tools: an MCP server on the window's state, run on the
/// chat's thread.
pub struct ChatHost {
    server: Server,
    link: Link,
}

impl shapeit_chat::ToolHost for ChatHost {
    fn tools(&self) -> Vec<(&'static str, &'static str, serde_json::Value)> {
        Server::chat_tools()
    }

    fn call(&mut self, name: &str, arguments: &serde_json::Value) -> (String, bool) {
        let link = self.link.clone();
        link.exchange(&mut self.server, |server| server.call_tool(name, arguments))
            .unwrap_or_else(|| ("window_gone: the window closed".into(), true))
    }
}

/// The selection as MCP names it: bodies, and picked parts after them.
pub(crate) fn selection_ids(workspace: &Workspace) -> Vec<String> {
    let mut ids: Vec<String> = workspace
        .selection
        .iter()
        .filter(|b| !workspace.parts.iter().any(|(p, _)| p == *b))
        .map(|b| body_id(*b))
        .collect();
    ids.extend(workspace.parts.iter().map(|(b, part)| {
        let body = body_id(*b);
        match part {
            Part::Body => body,
            Part::Face(k) => format!("{body}.f{k}"),
            Part::Edge(k) => format!("{body}.e{k}"),
            Part::Vertex(k) => format!("{body}.v{k}"),
        }
    }));
    ids
}

fn serve_client(stream: TcpStream, secret: &str, link: &Link) {
    let Ok(mut output) = stream.try_clone() else {
        return;
    };
    let mut input = BufReader::new(stream);
    if !live::check_secret(&mut input, secret) {
        return;
    }
    let mut server = Server::new();
    for line in input.lines() {
        let Ok(line) = line else {
            return;
        };
        let Some(answer) = link.exchange(&mut server, |server| server.handle_line(&line)) else {
            return;
        };
        if let Some(answer) = answer {
            let sent = output
                .write_all(answer.as_bytes())
                .and_then(|()| output.write_all(b"\n"))
                .and_then(|()| output.flush());
            if sent.is_err() {
                return;
            }
        }
    }
}
