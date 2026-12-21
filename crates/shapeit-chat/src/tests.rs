use std::cell::RefCell;

use super::*;

/// A model that answers from a script and keeps what it was sent.
struct Script {
    replies: RefCell<Vec<Value>>,
    sent: RefCell<Vec<Value>>,
}

impl Script {
    fn new(replies: Vec<Value>) -> Self {
        Self {
            replies: RefCell::new(replies.into_iter().rev().collect()),
            sent: RefCell::new(Vec::new()),
        }
    }
}

impl Transport for Script {
    fn complete(&self, _endpoint: &Endpoint, body: &Value) -> Result<Value, ChatError> {
        self.sent.borrow_mut().push(body.clone());
        self.replies
            .borrow_mut()
            .pop()
            .ok_or_else(|| ChatError::BadReply("script ran out".into()))
    }
}

struct Tools {
    calls: Vec<(String, Value)>,
}

impl ToolHost for Tools {
    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        vec![("run", "Runs a command.", json!({"type": "object"}))]
    }

    fn call(&mut self, name: &str, arguments: &Value) -> (String, bool) {
        self.calls.push((name.to_owned(), arguments.clone()));
        ("s2 model.sphere: made b2; in the proposal".into(), false)
    }
}

fn endpoint() -> Endpoint {
    Endpoint {
        address: "http://localhost:1/v1/".into(),
        model: "m".into(),
        key: Some("sk-test-0123456789abcdefghij".into()),
    }
}

fn tool_call(id: &str, name: &str, arguments: &str) -> Value {
    json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [
        {"id": id, "type": "function", "function": {"name": name, "arguments": arguments}}
    ]}}]})
}

fn words(text: &str) -> Value {
    json!({"choices": [{"message": {"role": "assistant", "content": text}}]})
}

#[test]
fn a_turn_runs_the_tools_the_model_asks_for_then_answers() {
    let script = Script::new(vec![
        tool_call(
            "c1",
            "run",
            r#"{"command":"model.sphere","arguments":{"radius":3}}"#,
        ),
        words("Added a sphere, b2."),
    ]);
    let mut tools = Tools { calls: Vec::new() };
    let mut chat = Conversation::default();
    let mut seen = Vec::new();
    chat.turn(
        &script,
        &endpoint(),
        &mut tools,
        "add a ball",
        &["b1.f2".to_owned()],
        &AtomicBool::new(false),
        &mut |e| seen.push(e.clone()),
    )
    .unwrap();
    assert_eq!(tools.calls.len(), 1);
    assert_eq!(tools.calls[0].1["arguments"]["radius"], 3);
    assert_eq!(chat.entries, seen);
    assert_eq!(chat.entries.len(), 3);
    assert_eq!(
        chat.entries[2],
        Entry::Assistant("Added a sphere, b2.".into())
    );

    let sent = script.sent.borrow();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["model"], "m");
    assert_eq!(sent[0]["tools"][0]["function"]["name"], "run");
    let first = &sent[0]["messages"];
    assert_eq!(first[0]["role"], "system");
    assert_eq!(first[1]["content"], "[selected: b1.f2]\nadd a ball");
    // The second request carries the call and its answer.
    let second = &sent[1]["messages"];
    assert_eq!(second[2]["tool_calls"][0]["id"], "c1");
    assert_eq!(second[3]["role"], "tool");
    assert_eq!(second[3]["tool_call_id"], "c1");
}

#[test]
fn keys_and_personal_paths_are_removed_before_sending() {
    let script = Script::new(vec![words("ok")]);
    let mut tools = Tools { calls: Vec::new() };
    let mut chat = Conversation::default();
    chat.turn(
        &script,
        &endpoint(),
        &mut tools,
        "my key is sk-test-0123456789abcdefghij and token=abc123secret",
        &[],
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    let body = script.sent.borrow()[0].to_string();
    assert!(!body.contains("sk-test-0123456789abcdefghij"), "{body}");
    assert!(!body.contains("abc123secret"), "{body}");
    // The panel still shows what the person wrote.
    assert!(matches!(&chat.entries[0], Entry::User(t) if t.contains("sk-test")));
}

#[test]
fn a_model_that_keeps_calling_tools_is_stopped() {
    let replies = (0..MAX_TOOL_CALLS + 5)
        .map(|k| tool_call(&format!("c{k}"), "run", "{}"))
        .collect();
    let script = Script::new(replies);
    let mut tools = Tools { calls: Vec::new() };
    let mut chat = Conversation::default();
    let result = chat.turn(
        &script,
        &endpoint(),
        &mut tools,
        "go",
        &[],
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(result, Err(ChatError::TooManyCalls));
    assert_eq!(tools.calls.len(), MAX_TOOL_CALLS);
    assert_eq!(
        chat.entries.last(),
        Some(&Entry::Error(ChatError::TooManyCalls))
    );
}

#[test]
fn no_address_and_cancel_end_the_turn_without_a_request() {
    let script = Script::new(vec![words("never")]);
    let mut tools = Tools { calls: Vec::new() };
    let mut chat = Conversation::default();
    let mut none = endpoint();
    none.address = " ".into();
    let r = chat.turn(
        &script,
        &none,
        &mut tools,
        "hi",
        &[],
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(r, Err(ChatError::NotSet));
    let r = chat.turn(
        &script,
        &endpoint(),
        &mut tools,
        "hi",
        &[],
        &AtomicBool::new(true),
        &mut |_| {},
    );
    assert_eq!(r, Err(ChatError::Cancelled));
    assert!(script.sent.borrow().is_empty());
}

#[test]
fn bad_arguments_are_told_to_the_model_not_run() {
    let script = Script::new(vec![tool_call("c1", "run", "{not json"), words("sorry")]);
    let mut tools = Tools { calls: Vec::new() };
    let mut chat = Conversation::default();
    chat.turn(
        &script,
        &endpoint(),
        &mut tools,
        "go",
        &[],
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert!(tools.calls.is_empty());
    assert!(matches!(&chat.entries[1], Entry::Tool { failed: true, .. }));
}

#[test]
fn api_errors_keep_their_sentence() {
    assert_eq!(
        error_message(r#"{"error":{"message":"Invalid API key","type":"auth"}}"#),
        "Invalid API key"
    );
    assert_eq!(error_message("Bad Gateway"), "Bad Gateway");
    assert_eq!(endpoint().url(), "http://localhost:1/v1/chat/completions");
}

/// The real local model, when its folder is named by `SHAPEIT_LOCAL_AI`:
/// it starts, answers through the key, and calls a tool when asked.
/// `SHAPEIT_LOCAL_AI=<folder> cargo test -p shapeit-chat -- --ignored real_local`
#[test]
#[ignore = "needs llama-server and a model in SHAPEIT_LOCAL_AI"]
fn real_local_model_calls_a_tool() {
    let dir = std::env::var_os("SHAPEIT_LOCAL_AI").unwrap();
    let files = local::files_in(std::path::Path::new(&dir)).unwrap();
    let model = local::LocalModel::new(files);
    let cancel = AtomicBool::new(false);
    let (endpoint, in_use) = model.start(&cancel).unwrap();

    // Without the key the server answers nothing.
    let mut keyless = endpoint.clone();
    keyless.key = None;
    let refused = Http::default().complete(&keyless, &json!({"messages": []}));
    assert!(
        matches!(refused, Err(ChatError::Refused { status: 401, .. })),
        "{refused:?}"
    );

    struct Sphere {
        calls: Vec<Value>,
    }
    impl ToolHost for Sphere {
        fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
            vec![(
                "run",
                "Runs a modelling command, such as model.sphere with arguments {\"radius\": mm}.",
                json!({"type": "object", "properties": {
                    "command": {"type": "string"},
                    "arguments": {"type": "object"}},
                    "required": ["command", "arguments"]}),
            )]
        }
        fn call(&mut self, _: &str, arguments: &Value) -> (String, bool) {
            self.calls.push(arguments.clone());
            ("s2 model.sphere: made b2; in the proposal".into(), false)
        }
    }
    let mut host = Sphere { calls: Vec::new() };
    let mut conversation = Conversation::default();
    let started = std::time::Instant::now();
    conversation
        .turn(
            &Http::default(),
            &endpoint,
            &mut host,
            "Add a sphere of radius 5 mm.",
            &[],
            &cancel,
            &mut |_| {},
        )
        .unwrap();
    eprintln!(
        "turn: {:?}, calls: {:?}, last: {:?}",
        started.elapsed(),
        host.calls,
        conversation.entries.last()
    );
    assert!(
        host.calls.iter().any(|c| c["command"] == "model.sphere"),
        "{:?}",
        host.calls
    );
    drop(in_use);
    model.stop();
}
