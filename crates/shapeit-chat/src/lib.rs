//! The chat of the window: a conversation with a model that answers and
//! calls the same tools MCP clients do.
//!
//! The model is any OpenAI-compatible chat completions API (the address and
//! model name are in the settings, the key in the keyring). A turn sends the
//! conversation, runs the tools the model asks for, and repeats until the
//! model answers in words, at most [`MAX_TOOL_CALLS`] tool calls a turn.
//! Everything that leaves the computer goes through the redactor first.
//! What the model changes becomes a proposal the person accepts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use shapeit_redact::Redactor;

pub mod local;

/// Tool calls one turn may make before it is stopped.
pub const MAX_TOOL_CALLS: usize = 24;

/// Longest reply read from the model, in bytes.
const REPLY_LIMIT: u64 = 4 * 1024 * 1024;

const SYSTEM: &str = "You are the assistant inside ShapeIt, a CAD program. \
Answer in the language the person writes in, briefly. Units are millimetres. \
Ids: bodies b<n>, faces b<n>.f<k>, edges b<n>.e<k>, vertices b<n>.v<k>, steps s<n>. \
Read the model with document_summary, list, inspect, topology and measure; \
`selection` names what the person selected. Change it with `run` (`commands` lists \
what run takes). Your changes become a proposal the person accepts or rejects in the \
window; say what you changed and what to check. Never invent ids or numbers: read them.";

/// Where the model is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// Base address, such as `https://api.openai.com/v1`.
    pub address: String,
    pub model: String,
    pub key: Option<String>,
}

impl Endpoint {
    fn url(&self) -> String {
        format!("{}/chat/completions", self.address.trim_end_matches('/'))
    }
}

/// Why a turn did not end with an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatError {
    /// No address is set.
    NotSet,
    /// The model could not be reached.
    Network(String),
    /// The model answered with an HTTP error.
    Refused { status: u16, message: String },
    /// The answer was not what the API should send.
    BadReply(String),
    /// The person stopped the turn.
    Cancelled,
    /// The model kept calling tools.
    TooManyCalls,
    /// The local model could not start.
    Local(String),
}

impl ChatError {
    /// Fluent key of the message, and its arguments.
    pub fn message_key(&self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            ChatError::NotSet => ("chat-error-not-set", Vec::new()),
            ChatError::Network(why) => ("chat-error-network", vec![("reason", why.clone())]),
            ChatError::Refused { status, message } => (
                "chat-error-refused",
                vec![("status", status.to_string()), ("reason", message.clone())],
            ),
            ChatError::BadReply(why) => ("chat-error-bad-reply", vec![("reason", why.clone())]),
            ChatError::Cancelled => ("chat-error-cancelled", Vec::new()),
            ChatError::Local(why) => ("chat-error-local", vec![("reason", why.clone())]),
            ChatError::TooManyCalls => (
                "chat-error-too-many-calls",
                vec![("count", MAX_TOOL_CALLS.to_string())],
            ),
        }
    }
}

/// Sends one request to the model; a trait so tests need no network.
pub trait Transport {
    fn complete(&self, endpoint: &Endpoint, body: &Value) -> Result<Value, ChatError>;
}

/// The real network.
pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .user_agent(concat!("ShapeIt/", env!("CARGO_PKG_VERSION")))
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl Transport for Http {
    fn complete(&self, endpoint: &Endpoint, body: &Value) -> Result<Value, ChatError> {
        let mut request = self
            .agent
            .post(&endpoint.url())
            .header("Content-Type", "application/json");
        if let Some(key) = &endpoint.key {
            request = request.header("Authorization", &format!("Bearer {key}"));
        }
        let mut response = request
            .send(body.to_string().as_str())
            .map_err(|e| ChatError::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(REPLY_LIMIT)
            .read_to_string()
            .map_err(|e| ChatError::Network(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(ChatError::Refused {
                status,
                message: error_message(&text),
            });
        }
        serde_json::from_str(&text).map_err(|e| ChatError::BadReply(e.to_string()))
    }
}

/// The sentence of an API error body, or its start.
fn error_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.chars().take(200).collect())
}

/// What the chat's tools are: the window's MCP server.
pub trait ToolHost {
    /// Name, description and argument schema of each tool.
    fn tools(&self) -> Vec<(&'static str, &'static str, Value)>;
    /// Runs a tool; returns its text and whether it failed.
    fn call(&mut self, name: &str, arguments: &Value) -> (String, bool);
}

/// One line of the conversation as the panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    User(String),
    Assistant(String),
    Tool {
        name: String,
        arguments: String,
        result: String,
        failed: bool,
    },
    Error(ChatError),
}

/// A conversation: what the panel shows, and the messages the API gets.
#[derive(Clone, Debug, Default)]
pub struct Conversation {
    pub entries: Vec<Entry>,
    messages: Vec<Value>,
}

impl Conversation {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Records a message that could not be sent, and why.
    pub fn fail(&mut self, text: &str, error: ChatError, seen: &mut dyn FnMut(&Entry)) {
        for entry in [Entry::User(text.to_owned()), Entry::Error(error)] {
            seen(&entry);
            self.entries.push(entry);
        }
    }

    /// One turn: `text` from the person, with `pinned` ids of what they
    /// selected, then tool calls until the model answers. `cancel` stops it
    /// between requests; `seen` gets each new entry as it comes.
    #[allow(clippy::too_many_arguments)]
    pub fn turn(
        &mut self,
        transport: &dyn Transport,
        endpoint: &Endpoint,
        host: &mut dyn ToolHost,
        text: &str,
        pinned: &[String],
        cancel: &AtomicBool,
        seen: &mut dyn FnMut(&Entry),
    ) -> Result<(), ChatError> {
        let result = self.run_turn(transport, endpoint, host, text, pinned, cancel, seen);
        if let Err(e) = &result {
            let entry = Entry::Error(e.clone());
            seen(&entry);
            self.entries.push(entry);
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn run_turn(
        &mut self,
        transport: &dyn Transport,
        endpoint: &Endpoint,
        host: &mut dyn ToolHost,
        text: &str,
        pinned: &[String],
        cancel: &AtomicBool,
        seen: &mut dyn FnMut(&Entry),
    ) -> Result<(), ChatError> {
        if endpoint.address.trim().is_empty() {
            return Err(ChatError::NotSet);
        }
        let mut redactor = Redactor::for_current_user();
        if let Some(key) = &endpoint.key {
            redactor = redactor.with_secret(key.clone());
        }
        let entry = Entry::User(text.to_owned());
        seen(&entry);
        self.entries.push(entry);
        let content = if pinned.is_empty() {
            text.to_owned()
        } else {
            format!("[selected: {}]\n{text}", pinned.join(", "))
        };
        self.messages
            .push(json!({ "role": "user", "content": redactor.redact(&content) }));
        let tools: Vec<Value> = host
            .tools()
            .into_iter()
            .map(|(name, description, schema)| {
                json!({ "type": "function", "function": {
                    "name": name, "description": description, "parameters": schema } })
            })
            .collect();
        let mut calls = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(ChatError::Cancelled);
            }
            let mut messages = vec![json!({ "role": "system", "content": SYSTEM })];
            messages.extend(self.messages.iter().cloned());
            let body = json!({
                "model": endpoint.model,
                "messages": messages,
                "tools": tools,
            });
            let reply = transport.complete(endpoint, &body)?;
            let message = reply
                .pointer("/choices/0/message")
                .cloned()
                .ok_or_else(|| ChatError::BadReply("no choices[0].message".into()))?;
            let tool_calls: Vec<Value> = message
                .get("tool_calls")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            // Keep what the API needs to see again: role, text, calls.
            let mut kept = json!({ "role": "assistant", "content": message.get("content").cloned().unwrap_or(Value::Null) });
            if !tool_calls.is_empty() {
                kept["tool_calls"] = Value::Array(tool_calls.clone());
            }
            self.messages.push(kept);
            if tool_calls.is_empty() {
                let text = message
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                let entry = Entry::Assistant(text);
                seen(&entry);
                self.entries.push(entry);
                return Ok(());
            }
            for call in tool_calls {
                if calls == MAX_TOOL_CALLS {
                    // Answer the calls already asked, so the history stays
                    // valid for the next turn.
                    self.answer(&call, "stopped: too many tool calls in one turn");
                    continue;
                }
                if cancel.load(Ordering::Relaxed) {
                    self.answer(&call, "stopped by the person");
                    continue;
                }
                calls += 1;
                let name = call
                    .pointer("/function/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let raw = call
                    .pointer("/function/arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}")
                    .to_owned();
                let (result, failed) = match serde_json::from_str::<Value>(&raw) {
                    Ok(arguments) => host.call(&name, &arguments),
                    Err(e) => (format!("bad_arguments: not JSON: {e}"), true),
                };
                let entry = Entry::Tool {
                    name,
                    arguments: raw,
                    result: result.clone(),
                    failed,
                };
                seen(&entry);
                self.entries.push(entry);
                self.answer(&call, &redactor.redact(&result));
            }
            if calls >= MAX_TOOL_CALLS {
                return Err(ChatError::TooManyCalls);
            }
        }
    }

    fn answer(&mut self, call: &Value, content: &str) {
        let id = call.get("id").cloned().unwrap_or(Value::Null);
        self.messages
            .push(json!({ "role": "tool", "tool_call_id": id, "content": content }));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests;
