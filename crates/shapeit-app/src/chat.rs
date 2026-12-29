//! The chat panel beside the viewport. A turn runs on its own thread: the
//! model's requests and the tools it calls never hold up the window. What
//! the model changes arrives as a proposal, like an MCP client's.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use eframe::egui;
use shapeit_chat::local::LocalModel;
use shapeit_chat::{ChatError, Conversation, Endpoint, Entry, Transport};
use shapeit_i18n::Localizer;
use shapeit_settings::ChatSettings;

use crate::bridge::ChatHost;

/// A turn under way.
struct Running {
    cancel: Arc<AtomicBool>,
    done: mpsc::Receiver<Conversation>,
}

/// The model a turn talks to.
pub enum Model {
    /// An address from the settings.
    Remote(Endpoint),
    /// The local model shipped with the program, started on demand.
    Local(Arc<LocalModel>),
}

/// What the panel asks of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAction {
    OpenSettings,
    PinSelection,
    Accept,
    Reject,
}

pub struct ChatPanel {
    pub open: bool,
    input: String,
    /// Ids of what the person pinned for the next message.
    pub pinned: Vec<String>,
    /// The conversation between turns; taken by the turn's thread.
    conversation: Conversation,
    /// What the panel shows: the conversation, and the turn as it goes.
    shown: Arc<Mutex<Vec<Entry>>>,
    running: Option<Running>,
    transport: Arc<dyn Transport + Send + Sync>,
}

impl Default for ChatPanel {
    fn default() -> Self {
        Self::with_transport(Arc::new(shapeit_chat::Http::default()))
    }
}

impl ChatPanel {
    pub fn with_transport(transport: Arc<dyn Transport + Send + Sync>) -> Self {
        Self {
            open: false,
            input: String::new(),
            pinned: Vec::new(),
            conversation: Conversation::default(),
            shown: Arc::new(Mutex::new(Vec::new())),
            running: None,
            transport,
        }
    }

    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// Takes a finished turn back.
    pub fn poll(&mut self) {
        let Some(running) = &self.running else {
            return;
        };
        match running.done.try_recv() {
            Ok(conversation) => {
                self.conversation = conversation;
                self.running = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => self.running = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.shown.lock().map(|e| e.clone()).unwrap_or_default()
    }

    /// Sends what the person wrote.
    pub fn send(&mut self, ctx: &egui::Context, model: Model, host: ChatHost) {
        let text = self.input.trim().to_owned();
        if text.is_empty() || self.busy() {
            return;
        }
        self.input.clear();
        let pinned = std::mem::take(&mut self.pinned);
        let mut conversation = std::mem::take(&mut self.conversation);
        let shown = self.shown.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let (done, receive) = mpsc::channel();
        let transport = self.transport.clone();
        let (stop, ctx) = (cancel.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("shapeit-chat".into())
            .spawn(move || {
                let mut host = host;
                let mut seen = |entry: &Entry| {
                    if let Ok(mut shown) = shown.lock() {
                        shown.push(entry.clone());
                    }
                    ctx.request_repaint();
                };
                // The local model is held in use for the whole turn, so it
                // is not stopped as idle while it answers.
                let started = match model {
                    Model::Remote(endpoint) => Ok((endpoint, None)),
                    Model::Local(local) => local
                        .start(&stop)
                        .map(|(endpoint, in_use)| (endpoint, Some(in_use))),
                };
                match started {
                    Ok((endpoint, _in_use)) => {
                        let _ = conversation.turn(
                            transport.as_ref(),
                            &endpoint,
                            &mut host,
                            &text,
                            &pinned,
                            &stop,
                            &mut seen,
                        );
                    }
                    Err(error) => conversation.fail(&text, error, &mut seen),
                }
                let _ = done.send(conversation);
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.running = Some(Running {
                cancel,
                done: receive,
            });
        }
    }

    pub fn stop(&self) {
        if let Some(running) = &self.running {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Starts a new conversation.
    pub fn clear(&mut self) {
        if self.busy() {
            return;
        }
        self.conversation = Conversation::default();
        if let Ok(mut shown) = self.shown.lock() {
            shown.clear();
        }
    }

    /// Draws the panel. `send` is set when the person sends a message;
    /// `chat_proposal` when the open proposal is the chat's.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Localizer,
        settings: &ChatSettings,
        local: bool,
        chat_proposal: bool,
        send: &mut bool,
    ) -> Option<ChatAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.heading(tr.tr("chat-title"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.busy(), egui::Button::new(tr.tr("chat-new")))
                    .clicked()
                {
                    self.clear();
                }
            });
        });
        ui.separator();
        let remote = !settings.address.trim().is_empty();
        if !remote && local {
            // Plan item 41: say what the small model can do.
            ui.label(egui::RichText::new(tr.tr("chat-local-note")).weak().small());
        }
        if !remote && !local {
            ui.label(egui::RichText::new(tr.tr("chat-empty-title")).strong());
            ui.label(tr.tr("chat-empty-setup"));
            ui.label(tr.tr("chat-empty-mcp"));
            if ui.button(tr.tr("chat-open-settings")).clicked() {
                action = Some(ChatAction::OpenSettings);
            }
            return action;
        }

        let entries = self.entries();
        let input_height = 96.0;
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .max_height((ui.available_height() - input_height).max(80.0))
            .show(ui, |ui| {
                if entries.is_empty() {
                    ui.weak(tr.tr("chat-hint"));
                }
                for entry in &entries {
                    show_entry(ui, tr, entry);
                }
                if self.busy() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr.tr("chat-thinking"));
                    });
                }
                if chat_proposal && !self.busy() {
                    ui.horizontal(|ui| {
                        ui.label(tr.tr("chat-proposal"));
                        if ui.button(tr.tr("proposal-accept")).clicked() {
                            action = Some(ChatAction::Accept);
                        }
                        if ui.button(tr.tr("proposal-reject")).clicked() {
                            action = Some(ChatAction::Reject);
                        }
                    });
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr.tr("chat-pin"))
                .on_hover_text(tr.tr("chat-pin-hint"))
                .clicked()
            {
                action = Some(ChatAction::PinSelection);
            }
            let mut unpin = None;
            for (i, id) in self.pinned.iter().enumerate() {
                if ui
                    .small_button(format!("{id} ×"))
                    .on_hover_text(tr.tr("chat-unpin"))
                    .clicked()
                {
                    unpin = Some(i);
                }
            }
            if let Some(i) = unpin {
                self.pinned.remove(i);
            }
        });
        let label = ui.label(tr.tr("chat-input-label"));
        let edit = ui
            .add(
                egui::TextEdit::multiline(&mut self.input)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(tr.tr("chat-input-hint"))
                    .id_salt("chat-input"),
            )
            .labelled_by(label.id);
        let enter =
            edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
        ui.horizontal(|ui| {
            if self.busy() {
                if ui.button(tr.tr("chat-stop")).clicked() {
                    self.stop();
                }
            } else if ui.button(tr.tr("chat-send")).clicked() || enter {
                // Enter adds a line break before it is seen here.
                let trimmed = self.input.trim_end_matches(['\n', '\r']).len();
                self.input.truncate(trimmed);
                *send = true;
            }
        });
        action
    }
}

fn show_entry(ui: &mut egui::Ui, tr: &Localizer, entry: &Entry) {
    match entry {
        Entry::User(text) => {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr.tr("chat-you")).strong());
            ui.add(egui::Label::new(text).selectable(true));
        }
        Entry::Assistant(text) => {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr.tr("chat-assistant")).strong());
            ui.add(egui::Label::new(text).selectable(true));
        }
        Entry::Tool {
            name,
            result,
            failed,
            ..
        } => {
            let line: String = result.chars().take(160).collect();
            let text = format!("{name}: {line}");
            if *failed {
                ui.colored_label(ui.visuals().warn_fg_color, text);
            } else {
                ui.weak(text);
            }
        }
        Entry::Error(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error_text(tr, error));
        }
    }
}

/// The message of `error` in the language of the window.
pub fn error_text(tr: &Localizer, error: &ChatError) -> String {
    let (key, args) = error.message_key();
    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    tr.tr_args(key, &args)
}

#[cfg(test)]
impl ChatPanel {
    /// Waits for the turn under way.
    pub fn wait(&mut self) {
        let started = std::time::Instant::now();
        while self.busy() && started.elapsed() < std::time::Duration::from_secs(60) {
            self.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    pub fn set_input(&mut self, text: &str) {
        self.input = text.to_owned();
    }
}
