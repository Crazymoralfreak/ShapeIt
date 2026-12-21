//! The update dialog: the check runs on a background thread, the window
//! only shows its result. Nothing is downloaded before "Update".

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use shapeit_i18n::Localizer;
use shapeit_update::install::InstallKind;
use shapeit_update::{Offer, UpdateError};

/// Where the releases are, for copies that do not update themselves.
pub const RELEASES_URL: &str = "https://github.com/Crazymoralfreak/ShapeIt/releases/latest";

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

enum Message {
    Checked(Result<Option<Offer>, UpdateError>),
    Installed(Result<(), String>),
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking {
        /// Shown to the user; an automatic check stays silent unless it
        /// finds something.
        manual: bool,
    },
    UpToDate,
    Offer(Offer),
    Installing,
    Installed,
    Failed {
        message: String,
        next: String,
    },
}

/// What the user decided in the dialog, for the settings to remember.
pub enum Decision {
    Skip(String),
}

pub struct Updater {
    pub kind: InstallKind,
    exe: Option<PathBuf>,
    state: State,
    receiver: Option<Receiver<Message>>,
}

impl Updater {
    pub fn new() -> Self {
        let exe = std::env::current_exe().ok();
        let kind = exe
            .as_deref()
            .map_or(InstallKind::Unmanaged, InstallKind::detect);
        Self {
            kind,
            exe,
            state: State::Idle,
            receiver: None,
        }
    }

    pub fn is_checking(&self) -> bool {
        matches!(self.state, State::Checking { .. } | State::Installing)
    }

    /// Starts a check in the background.
    pub fn check(&mut self, ctx: &egui::Context, skipped: Option<String>, manual: bool) {
        if self.is_checking() {
            return;
        }
        let (send, receive) = channel();
        let ctx = ctx.clone();
        let skipped = if manual { None } else { skipped };
        std::thread::spawn(move || {
            let result = shapeit_update::check(
                &shapeit_update::HttpFetch::default(),
                shapeit_update::MANIFEST_URL,
                env!("CARGO_PKG_VERSION"),
                skipped.as_deref(),
            );
            let _ = send.send(Message::Checked(result));
            ctx.request_repaint();
        });
        self.receiver = Some(receive);
        self.state = State::Checking { manual };
    }

    fn install(&mut self, ctx: &egui::Context, offer: Offer) {
        let Some(exe) = self.exe.clone() else { return };
        let kind = self.kind;
        let (send, receive) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = shapeit_update::download(
                &shapeit_update::HttpFetch::default(),
                &offer,
                shapeit_update::PUBLIC_KEY,
            )
            .map_err(|e| e.to_string())
            .and_then(|data| {
                shapeit_update::install::apply(kind, &exe, &data).map_err(|e| e.to_string())
            });
            let _ = send.send(Message::Installed(result));
            ctx.request_repaint();
        });
        self.receiver = Some(receive);
        self.state = State::Installing;
    }

    fn poll(&mut self, tr: &Localizer) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let Ok(message) = receiver.try_recv() else {
            return;
        };
        self.receiver = None;
        self.state = match (message, &self.state) {
            (Message::Checked(Ok(Some(offer))), _) => State::Offer(offer),
            (Message::Checked(Ok(None)), State::Checking { manual: true }) => State::UpToDate,
            (Message::Checked(Ok(None)), _) => State::Idle,
            (Message::Checked(Err(e)), State::Checking { manual: true }) => {
                let (message, next) = e.message_keys();
                let reason = e.to_string();
                State::Failed {
                    message: tr.tr_args(message, &[("reason", &reason)]),
                    next: tr.tr(next),
                }
            }
            // An automatic check that failed is not worth a dialog.
            (Message::Checked(Err(_)), _) => State::Idle,
            (Message::Installed(Ok(())), _) => State::Installed,
            (Message::Installed(Err(reason)), _) => State::Failed {
                message: tr.tr_args("update-error-install", &[("reason", &reason)]),
                next: tr.tr("update-error-install-next"),
            },
        };
    }

    /// Draws the dialog, if there is one. Returns what the user decided.
    pub fn show(&mut self, ctx: &egui::Context, tr: &Localizer) -> Option<Decision> {
        self.poll(tr);
        let mut decision = None;
        let mut next_state = None;
        let title = tr.tr("cmd-check-updates");
        let window = egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO);
        match &self.state {
            State::Idle | State::Checking { manual: false } => {}
            State::Checking { manual: true } => {
                window.show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr.tr("update-checking"));
                    });
                });
            }
            State::UpToDate => {
                window.show(ctx, |ui| {
                    ui.label(tr.tr("update-none"));
                    if ui.button(tr.tr("notice-dismiss")).clicked() {
                        next_state = Some(State::Idle);
                    }
                });
            }
            State::Offer(offer) => {
                let offer = offer.clone();
                window.show(ctx, |ui| {
                    ui.heading(tr.tr_args("update-available", &[("version", &offer.version)]));
                    if !offer.notes.is_empty() {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                ui.label(&offer.notes);
                            });
                    }
                    ui.add_space(8.0);
                    if self.kind.self_updating() {
                        ui.horizontal(|ui| {
                            if ui.button(tr.tr("update-now")).clicked() {
                                next_state = Some(State::Installing);
                            }
                            if ui.button(tr.tr("update-later")).clicked() {
                                next_state = Some(State::Idle);
                            }
                            if ui.button(tr.tr("update-skip")).clicked() {
                                decision = Some(Decision::Skip(offer.version.clone()));
                                next_state = Some(State::Idle);
                            }
                        });
                    } else {
                        ui.label(tr.tr("update-portable"));
                        ui.horizontal(|ui| {
                            if ui.button(tr.tr("update-open-page")).clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(RELEASES_URL));
                                next_state = Some(State::Idle);
                            }
                            if ui.button(tr.tr("update-later")).clicked() {
                                next_state = Some(State::Idle);
                            }
                        });
                    }
                });
                if matches!(next_state, Some(State::Installing)) {
                    self.install(ctx, offer);
                    next_state = None;
                }
            }
            State::Installing => {
                window.show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr.tr("update-downloading"));
                    });
                });
            }
            State::Installed => {
                window.show(ctx, |ui| {
                    ui.label(tr.tr("update-ready"));
                });
                if self.kind != InstallKind::Nsis
                    && let Some(exe) = &self.exe
                {
                    let _ = shapeit_update::install::restart(exe);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            State::Failed { message, next } => {
                let (message, next) = (message.clone(), next.clone());
                window.show(ctx, |ui| {
                    ui.colored_label(ui.visuals().error_fg_color, message);
                    ui.label(next);
                    if ui.button(tr.tr("notice-dismiss")).clicked() {
                        next_state = Some(State::Idle);
                    }
                });
            }
        }
        if let Some(state) = next_state {
            self.state = state;
        }
        decision
    }
}
