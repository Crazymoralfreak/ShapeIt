//! Plan Д-15: scripts in the window. The editor writes and runs a Rhai
//! script with its errors on their lines; a script goes in as a step whose
//! card sets its parameters, or runs once on the open document. Scripts
//! saved by the user become commands of the command finder (Ctrl+K), which
//! finds every command of the program by its name.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use eframe::egui::{self, Color32, Rect, RichText, pos2, text::LayoutJob, vec2};
use shapeit_commands::{COMMANDS, CommandId};
use shapeit_document::scripts::{self, ErrorKind, Limits, Outcome, ParamDecl, ScriptError};
use shapeit_document::{Operation, StepId};
use shapeit_i18n::Localizer;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// A new script starts from this.
const TEMPLATE: &str = r#"// A box whose size is set in the step's card.
let size = param("size", 20.0, 1.0, 500.0);
run("model.box", #{ size: [size, size, size / 2.0] });
"#;

/// The editor, the open card, the finder and the user's saved scripts.
pub struct ScriptsUi {
    folder: Option<PathBuf>,
    pub editor: Option<Editor>,
    pub card: Option<ScriptCard>,
    pub find: Option<Finder>,
    saved: Option<Vec<Saved>>,
}

impl ScriptsUi {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            editor: None,
            card: None,
            find: None,
            saved: None,
        }
    }
}

/// A script saved by the user as a command.
#[derive(Clone)]
pub(crate) struct Saved {
    name: String,
    path: PathBuf,
}

/// What to do once a run ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum After {
    /// Show its parameters and output.
    Check,
    /// Put it in as a step, or into the step being edited.
    Step,
    /// Make its changes to the open document.
    Document,
}

struct Running {
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Outcome, ScriptError>>,
    after: After,
}

/// The script editor.
pub struct Editor {
    pub name: String,
    pub code: String,
    /// The step whose code is being changed.
    pub step: Option<StepId>,
    pub error: Option<ScriptError>,
    pub output: Vec<String>,
    pub params: Vec<ParamDecl>,
    pub notice: Option<String>,
    running: Option<Running>,
}

impl Editor {
    fn new(name: String, code: String, step: Option<StepId>) -> Self {
        Self {
            name,
            code,
            step,
            error: None,
            output: Vec::new(),
            params: Vec::new(),
            notice: None,
            running: None,
        }
    }

    pub fn running(&self) -> bool {
        self.running.is_some()
    }
}

/// The card of a script step.
pub struct ScriptCard {
    pub step: StepId,
    pub fields: Vec<(ParamDecl, String)>,
    pub error: Option<String>,
}

/// The command finder.
pub struct Finder {
    pub query: String,
    pub chosen: usize,
    focus: bool,
}

/// What the finder offers.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Command(CommandId),
    Script(PathBuf),
    Example(&'static str),
    /// A part of the library, by its generator's id.
    Part(&'static str),
}

fn number_text(value: f64) -> String {
    let rounded = (value * 1e6).round() / 1e6;
    format!("{rounded}")
}

/// What the user should do about an error, in their language.
fn error_key(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Syntax => "script-error-syntax",
        ErrorKind::TooLong => "script-error-too-long",
        ErrorKind::Stopped => "script-error-stopped",
        ErrorKind::UnknownFunction => "script-error-function",
        ErrorKind::UnknownVariable => "script-error-variable",
        ErrorKind::Command => "script-error-command",
        ErrorKind::Param => "script-error-param",
        ErrorKind::TooDeep => "script-error-deep",
        ErrorKind::NewerApi => "script-error-newer",
        ErrorKind::Other => "script-error-other",
    }
}

fn example_key(key: &str) -> &'static str {
    match key {
        "script-example-hex-shelf" => "script-example-hex-shelf",
        _ => "script-example",
    }
}

const KEYWORDS: &[&str] = &[
    "let", "const", "fn", "if", "else", "while", "loop", "for", "in", "return", "throw", "break",
    "continue", "true", "false", "do", "until", "switch", "private",
];
const API: &[&str] = &["run", "param", "variable", "print"];

/// The code coloured: keywords, the functions of ShapeIt, strings, numbers
/// and comments; the line of the error has a band behind it.
pub fn highlight(code: &str, palette: &Palette, error_line: Option<usize>) -> LayoutJob {
    let font = egui::FontId::monospace(13.0);
    let mut job = LayoutJob::default();
    let plain = palette.text;
    let band = palette.danger.gamma_multiply(0.18);
    let mut line = 1usize;
    let push = |job: &mut LayoutJob, text: &str, color: Color32, line: usize| {
        let mut format = egui::TextFormat::simple(font.clone(), color);
        if Some(line) == error_line {
            format.background = band;
        }
        job.append(text, 0.0, format);
    };
    let chars: Vec<(usize, char)> = code.char_indices().collect();
    let mut i = 0;
    let slice = |from: usize, to: usize| -> &str {
        let a = chars.get(from).map_or(code.len(), |c| c.0);
        let b = chars.get(to).map_or(code.len(), |c| c.0);
        &code[a..b]
    };
    while i < chars.len() {
        let c = chars[i].1;
        let next = chars.get(i + 1).map(|c| c.1);
        let start = i;
        let color;
        if c == '\n' {
            push(&mut job, "\n", plain, line);
            line += 1;
            i += 1;
            continue;
        } else if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i].1 != '\n' {
                i += 1;
            }
            color = palette.text_muted;
        } else if c == '/' && next == Some('*') {
            // A block comment, one line at a time for the band.
            i += 2;
            push(&mut job, slice(start, i), palette.text_muted, line);
            let mut from = i;
            while i < chars.len()
                && !(chars[i].1 == '*' && chars.get(i + 1).map(|c| c.1) == Some('/'))
            {
                if chars[i].1 == '\n' {
                    push(&mut job, slice(from, i + 1), palette.text_muted, line);
                    line += 1;
                    from = i + 1;
                }
                i += 1;
            }
            i = (i + 2).min(chars.len());
            push(&mut job, slice(from, i), palette.text_muted, line);
            continue;
        } else if c == '"' || c == '`' || c == '\'' {
            i += 1;
            while i < chars.len() && chars[i].1 != c && chars[i].1 != '\n' {
                if chars[i].1 == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            color = palette.success;
        } else if c.is_ascii_digit() {
            while i < chars.len()
                && (chars[i].1.is_ascii_alphanumeric() || chars[i].1 == '.' || chars[i].1 == '_')
            {
                // `0..3` is a range, not a number with two points.
                if chars[i].1 == '.' && chars.get(i + 1).map(|c| c.1) == Some('.') {
                    break;
                }
                i += 1;
            }
            color = palette.warning;
        } else if c.is_alphabetic() || c == '_' {
            while i < chars.len() && (chars[i].1.is_alphanumeric() || chars[i].1 == '_') {
                i += 1;
            }
            let word = slice(start, i);
            color = if KEYWORDS.contains(&word) {
                palette.accent
            } else if API.contains(&word) {
                palette.diff_changed
            } else {
                plain
            };
        } else {
            i += 1;
            color = plain;
        }
        push(&mut job, slice(start, i), color, line);
    }
    job
}

/// Whether every word of `query` is in `text`, case ignored.
pub fn matches(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| text.contains(word))
}

fn list_saved(folder: &Option<PathBuf>) -> Vec<Saved> {
    let Some(folder) = folder else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<Saved> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rhai"))
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some(Saved { name, path })
        })
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

/// A file name from a script's name.
fn file_name(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{}.rhai", clean.trim_matches('.'))
}

/// Other words a command is looked for by.
fn also_key(id: CommandId) -> Option<&'static str> {
    match id {
        CommandId::Pattern => Some("cmd-pattern-also"),
        CommandId::Clashes => Some("cmd-clashes-also"),
        _ => None,
    }
}

/// The finder's list for `query`: label, hint at the right, what it does.
pub(crate) fn found(tr: &Localizer, saved: &[Saved], query: &str) -> Vec<(String, String, Found)> {
    let mut out = Vec::new();
    for command in COMMANDS {
        if command.id == CommandId::FindCommand {
            continue;
        }
        let label = tr.tr(command.label_key);
        let menu = tr.tr(command.menu.label_key());
        // Other words for the command, where it has any: what is inside its
        // card, or what people call it elsewhere.
        let also = also_key(command.id).map(|k| tr.tr(k)).unwrap_or_default();
        if matches(
            query,
            &format!("{label} {} {menu} {also}", command.id.name()),
        ) {
            out.push((label, menu, Found::Command(command.id)));
        }
    }
    let script = tr.tr("script-of-user");
    for s in saved {
        if matches(query, &format!("{} {script}", s.name)) {
            out.push((
                s.name.clone(),
                script.clone(),
                Found::Script(s.path.clone()),
            ));
        }
    }
    let example = tr.tr("script-example");
    for (key, code) in scripts::EXAMPLES {
        let label = tr.tr(example_key(key));
        if matches(query, &format!("{label} {example}")) {
            out.push((label, example.clone(), Found::Example(code)));
        }
    }
    // The parts of the library, once something is typed: unasked they would
    // only lengthen the list.
    let words = query.trim().to_lowercase();
    if !words.is_empty() {
        let library = tr.tr("cmd-parts");
        for part in shapeit_library::GENERATORS {
            if crate::parts_ui::matches(tr, part, &words) {
                out.push((tr.tr(part.label_key), library.clone(), Found::Part(part.id)));
            }
        }
    }
    out
}

impl ShapeItApp {
    /// Opens the editor: a new script, or the code of script step `step`.
    pub(crate) fn open_script_editor(&mut self, step: Option<StepId>) {
        let editor = match step.and_then(|s| self.workspace.document().step(s)) {
            Some(shapeit_document::model::Step {
                operation: Operation::Script { name, code, .. },
                ..
            }) => Editor::new(name.clone(), code.clone(), step),
            _ => Editor::new(self.tr.tr("script-default-name"), TEMPLATE.to_owned(), None),
        };
        self.scripts.editor = Some(editor);
    }

    /// Starts running the editor's script; the result comes in
    /// [`Self::poll_script`].
    pub(crate) fn start_script(&mut self, after: After) {
        let document = match after {
            After::Document => self.workspace.document().clone(),
            After::Check | After::Step => shapeit_document::Document::new(),
        };
        let params = match (after, &self.scripts.editor) {
            (
                After::Step,
                Some(Editor {
                    step: Some(step), ..
                }),
            ) => match self.workspace.document().step(*step).map(|s| &s.operation) {
                Some(Operation::Script { params, .. }) => params.clone(),
                _ => BTreeMap::new(),
            },
            _ => BTreeMap::new(),
        };
        let Some(editor) = &mut self.scripts.editor else {
            return;
        };
        if editor.running.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (send, result) = mpsc::channel();
        let code = editor.code.clone();
        let flag = stop.clone();
        let spawned = std::thread::Builder::new()
            .name("shapeit-script".into())
            .spawn(move || {
                // Kept params that the new code no longer asks for are
                // dropped when the step is made.
                let outcome = scripts::run(&code, &params, document, Limits::default(), Some(flag));
                let _ = send.send(outcome);
            });
        if spawned.is_err() {
            editor.notice = Some(self.tr.tr("script-error-other"));
            return;
        }
        editor.error = None;
        editor.notice = None;
        editor.running = Some(Running {
            stop,
            result,
            after,
        });
    }

    /// Takes the result of a running script, if it has ended.
    pub(crate) fn poll_script(&mut self) {
        let Some(editor) = &mut self.scripts.editor else {
            return;
        };
        let Some(running) = &editor.running else {
            return;
        };
        let result = match running.result.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(ScriptError {
                line: None,
                kind: ErrorKind::Other,
                detail: "the script stopped".into(),
            }),
        };
        let after = running.after;
        editor.running = None;
        let outcome = match result {
            Err(e) => {
                editor.error = Some(e);
                return;
            }
            Ok(o) => o,
        };
        editor.params = outcome.params.clone();
        editor.output = outcome.output.clone();
        match after {
            After::Check => editor.notice = Some(self.tr.tr("script-checked")),
            After::Document => {
                let label = format!("script {}", editor.name);
                editor.notice = Some(self.tr.tr("script-ran"));
                let document = outcome.document;
                self.workspace.change(&label, |d| *d = document);
            }
            After::Step => {
                let name = editor.name.trim().to_owned();
                let code = editor.code.clone();
                let step = editor.step;
                let kept = step
                    .and_then(|s| self.workspace.document().step(s))
                    .and_then(|s| match &s.operation {
                        Operation::Script { params, .. } => Some(params.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let params = outcome
                    .params
                    .iter()
                    .map(|p| {
                        (
                            p.name.clone(),
                            kept.get(&p.name).copied().unwrap_or(p.default),
                        )
                    })
                    .collect();
                let operation = Operation::Script {
                    name: if name.is_empty() {
                        self.tr.tr("script-default-name")
                    } else {
                        name
                    },
                    code,
                    params,
                    declared: outcome.params,
                    api: scripts::API,
                };
                let step = match step {
                    Some(step) => {
                        self.workspace
                            .change("script code", |d| d.replace_from(step, operation, None));
                        step
                    }
                    None => self.workspace.change("script", |d| {
                        let title = match &operation {
                            Operation::Script { name, .. } => name.clone(),
                            _ => String::new(),
                        };
                        let step = d.push(operation);
                        d.look_mut(step).name = title;
                        step
                    }),
                };
                self.scripts.editor = None;
                self.edit_script(step);
            }
        }
    }

    fn stop_script(&mut self) {
        if let Some(running) = self
            .scripts
            .editor
            .as_ref()
            .and_then(|e| e.running.as_ref())
        {
            running.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Saves the editor's script as a command of the user.
    pub(crate) fn save_script(&mut self) {
        let Some(editor) = &mut self.scripts.editor else {
            return;
        };
        let Some(folder) = &self.scripts.folder else {
            editor.notice = Some(self.tr.tr("blank-no-folder"));
            return;
        };
        if editor.name.trim().is_empty() {
            editor.notice = Some(self.tr.tr("script-no-name"));
            return;
        }
        let path = folder.join(file_name(&editor.name));
        let written =
            std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&path, &editor.code));
        editor.notice = Some(match written {
            Ok(()) => self.tr.tr("script-saved"),
            Err(e) => format!("{}: {e}", self.tr.tr("script-not-saved")),
        });
        self.scripts.saved = None;
    }

    /// The script editor window.
    pub(crate) fn script_editor(&mut self, ctx: &egui::Context) {
        self.poll_script();
        let Some(editor) = &self.scripts.editor else {
            return;
        };
        if editor.running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let palette = self.palette(ctx);
        let tr = &self.tr;
        let mut open = true;
        let mut action: Option<After> = None;
        let mut stop = false;
        let mut save = false;
        let mut example: Option<&'static str> = None;
        let Some(editor) = &mut self.scripts.editor else {
            return;
        };
        let title = if editor.step.is_some() {
            tr.tr("script-edit-title")
        } else {
            tr.tr("script-title")
        };
        let error_line = editor.error.as_ref().and_then(|e| e.line);
        crate::modal::window(ctx, title, &mut open)
            .id(egui::Id::unique("script-editor"))
            .default_size(vec2(620.0, 520.0))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .min_width(460.0)
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .fill(palette.surface_raised)
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let label =
                        ui.label(RichText::new(tr.tr("script-name")).color(palette.text_muted));
                    ui.add(egui::TextEdit::singleline(&mut editor.name).desired_width(220.0))
                        .labelled_by(label.id);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button(tr.tr("script-examples"), |ui| {
                            for (key, code) in scripts::EXAMPLES {
                                if ui.button(tr.tr(example_key(key))).clicked() {
                                    example = Some(code);
                                    ui.close();
                                }
                            }
                        });
                    });
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr.tr("script-api-hint"))
                        .small()
                        .color(palette.text_muted),
                );
                ui.add_space(6.0);
                let lines =
                    editor.code.lines().count().max(1) + usize::from(editor.code.ends_with('\n'));
                let free = (ui.available_height() - 150.0).max(180.0);
                egui::Frame::new()
                    .fill(palette.surface_sunken)
                    .stroke(egui::Stroke::new(1.0, palette.border))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::both()
                            .id_salt("script-code")
                            .max_height(free)
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    let mut gutter = LayoutJob::default();
                                    for n in 1..=lines {
                                        let color = if Some(n) == error_line {
                                            palette.danger
                                        } else {
                                            palette.text_muted
                                        };
                                        let text = if n < lines {
                                            format!("{n:>3}\n")
                                        } else {
                                            format!("{n:>3}")
                                        };
                                        gutter.append(
                                            &text,
                                            0.0,
                                            egui::TextFormat::simple(
                                                egui::FontId::monospace(13.0),
                                                color,
                                            ),
                                        );
                                    }
                                    ui.add(egui::Label::new(gutter).selectable(false));
                                    let mut layouter =
                                        |ui: &egui::Ui,
                                         text: &dyn egui::TextBuffer,
                                         _width: f32| {
                                            // No wrapping: each number stays with
                                            // its line; long lines scroll.
                                            let job =
                                                highlight(text.as_str(), &palette, error_line);
                                            ui.fonts_mut(|f| f.layout_job(job))
                                        };
                                    ui.add(
                                        egui::TextEdit::multiline(&mut editor.code)
                                            .code_editor()
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(14)
                                            .frame(egui::Frame::NONE)
                                            .layouter(&mut layouter),
                                    )
                                    .widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::TextInput,
                                            true,
                                            tr.tr("script-code"),
                                        )
                                    });
                                });
                            });
                    });
                ui.add_space(8.0);
                if let Some(error) = &editor.error {
                    egui::Frame::new()
                        .fill(palette.danger.gamma_multiply(0.12))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            let head = match error.line {
                                Some(line) => {
                                    tr.tr_args("script-error-line", &[("line", &line.to_string())])
                                }
                                None => tr.tr("script-error"),
                            };
                            ui.label(RichText::new(head).strong().color(palette.danger));
                            ui.label(tr.tr(error_key(error.kind)));
                            ui.label(
                                RichText::new(&error.detail)
                                    .small()
                                    .color(palette.text_muted),
                            );
                        });
                } else if let Some(notice) = &editor.notice {
                    ui.label(RichText::new(notice).color(palette.success));
                }
                if !editor.params.is_empty() {
                    let names: Vec<String> = editor
                        .params
                        .iter()
                        .map(|p| format!("{} = {}", p.name, number_text(p.default)))
                        .collect();
                    ui.label(
                        RichText::new(format!("{}: {}", tr.tr("script-params"), names.join(", ")))
                            .color(palette.text_muted),
                    );
                }
                for line in editor.output.iter().take(6) {
                    ui.label(
                        RichText::new(format!("› {line}"))
                            .monospace()
                            .color(palette.text_muted),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if editor.running() {
                        ui.spinner();
                        ui.label(tr.tr("script-running"));
                        if ui.button(tr.tr("script-stop")).clicked() {
                            stop = true;
                        }
                        return;
                    }
                    let main = if editor.step.is_some() {
                        tr.tr("script-update-step")
                    } else {
                        tr.tr("script-insert")
                    };
                    let button = egui::Button::new(RichText::new(main).color(palette.on_accent))
                        .fill(palette.accent)
                        .corner_radius(6.0);
                    if ui
                        .add(button)
                        .on_hover_text(tr.tr("script-insert-hint"))
                        .clicked()
                    {
                        action = Some(After::Step);
                    }
                    if ui
                        .button(tr.tr("script-run-document"))
                        .on_hover_text(tr.tr("script-run-document-hint"))
                        .clicked()
                    {
                        action = Some(After::Document);
                    }
                    if ui.button(tr.tr("script-check")).clicked() {
                        action = Some(After::Check);
                    }
                    if ui
                        .button(tr.tr("script-save"))
                        .on_hover_text(tr.tr("script-save-hint"))
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        if let Some(code) = example
            && let Some(editor) = &mut self.scripts.editor
        {
            editor.code = code.to_owned();
            editor.error = None;
            editor.params.clear();
            editor.output.clear();
        }
        if stop {
            self.stop_script();
        }
        if save {
            self.save_script();
        }
        if let Some(after) = action {
            self.start_script(after);
        }
        if !open {
            self.stop_script();
            self.scripts.editor = None;
        }
    }

    /// Opens the card of script step `step`.
    pub(crate) fn edit_script(&mut self, step: StepId) {
        let Some(Operation::Script {
            params, declared, ..
        }) = self.workspace.document().step(step).map(|s| &s.operation)
        else {
            return;
        };
        let fields = declared
            .iter()
            .map(|p| {
                let value = params.get(&p.name).copied().unwrap_or(p.default);
                (p.clone(), number_text(value))
            })
            .collect();
        self.scripts.card = Some(ScriptCard {
            step,
            fields,
            error: None,
        });
    }

    /// Puts the card's values into its step.
    pub(crate) fn script_changed(&mut self) {
        let Some(card) = &mut self.scripts.card else {
            return;
        };
        let Some(operation) = self
            .workspace
            .document()
            .step(card.step)
            .map(|s| s.operation.clone())
        else {
            self.scripts.card = None;
            return;
        };
        let mut params = BTreeMap::new();
        for (p, text) in &card.fields {
            let Ok(n) = shapeit_numbers::evaluate_plain(text.trim()) else {
                card.error = Some(self.tr.tr_args("blank-bad-number", &[("name", &p.name)]));
                return;
            };
            if p.min.is_some_and(|m| n < m) || p.max.is_some_and(|m| n > m) {
                let range = match (p.min, p.max) {
                    (Some(a), Some(b)) => format!("{} … {}", number_text(a), number_text(b)),
                    (Some(a), None) => format!("≥ {}", number_text(a)),
                    (None, Some(b)) => format!("≤ {}", number_text(b)),
                    (None, None) => String::new(),
                };
                card.error = Some(self.tr.tr_args(
                    "script-param-range",
                    &[("name", &p.name), ("range", &range)],
                ));
                return;
            }
            params.insert(p.name.clone(), n);
        }
        match scripts::with_params(&operation, params) {
            Err(e) => card.error = Some(e),
            Ok(next) => {
                card.error = None;
                let step = card.step;
                self.workspace.amend(|d| d.replace_from(step, next, None));
            }
        }
    }

    /// The card of the script step being edited, at the top right.
    pub(crate) fn script_card(&mut self, ctx: &egui::Context, viewport: Rect) {
        let Some(card) = &self.scripts.card else {
            return;
        };
        let Some(Operation::Script { name, .. }) = self
            .workspace
            .document()
            .step(card.step)
            .map(|s| s.operation.clone())
        else {
            self.scripts.card = None;
            return;
        };
        let palette = self.palette(ctx);
        let step_error = self
            .workspace
            .built
            .errors
            .iter()
            .find(|(s, _)| *s == card.step)
            .map(|(_, e)| e.detail.clone());
        let tr = &self.tr;
        let mut changed = false;
        let mut done = false;
        let mut code = false;
        let Some(card) = &mut self.scripts.card else {
            return;
        };
        let width = 312.0;
        egui::Area::new(egui::Id::unique("script-card"))
            .fixed_pos(crate::islands::card_corner(ctx, viewport, width))
            // Below the lists its fields open.
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(width - 24.0);
                        ui.label(RichText::new(&name).strong().size(15.0));
                        ui.label(
                            RichText::new(tr.tr("script-step"))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.add_space(8.0);
                        if card.fields.is_empty() {
                            ui.label(
                                RichText::new(tr.tr("script-no-params")).color(palette.text_muted),
                            );
                        }
                        egui::Grid::new("script-fields")
                            .num_columns(2)
                            .spacing(vec2(8.0, 6.0))
                            .show(ui, |ui| {
                                for (p, text) in &mut card.fields {
                                    let label =
                                        ui.label(RichText::new(&p.name).color(palette.text_muted));
                                    let range = match (p.min, p.max) {
                                        (Some(a), Some(b)) => {
                                            format!("{} … {}", number_text(a), number_text(b))
                                        }
                                        (Some(a), None) => format!("≥ {}", number_text(a)),
                                        (None, Some(b)) => format!("≤ {}", number_text(b)),
                                        (None, None) => String::new(),
                                    };
                                    let before = text.clone();
                                    let field = ui
                                        .add(
                                            egui::TextEdit::singleline(text)
                                                .desired_width(110.0)
                                                .hint_text(range.clone()),
                                        )
                                        .labelled_by(label.id);
                                    if !range.is_empty() {
                                        field.on_hover_text(range);
                                    }
                                    changed |= *text != before;
                                    ui.end_row();
                                }
                            });
                        if let Some(error) = card.error.as_ref().or(step_error.as_ref()) {
                            ui.colored_label(palette.danger, error);
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let button = egui::Button::new(
                                RichText::new(tr.tr("parts-done")).color(palette.on_accent),
                            )
                            .fill(palette.accent)
                            .corner_radius(6.0);
                            if ui.add(button).clicked() {
                                done = true;
                            }
                            if ui.button(tr.tr("script-edit-code")).clicked() {
                                code = true;
                            }
                        });
                    });
            });
        if changed {
            self.script_changed();
        }
        if code {
            let step = self.scripts.card.as_ref().map(|c| c.step);
            self.scripts.card = None;
            self.open_script_editor(step);
        } else if done {
            self.scripts.card = None;
        }
    }

    /// The user's saved scripts by name, read again after a save.
    pub(crate) fn saved_scripts(&mut self) -> Vec<(String, PathBuf)> {
        let folder = &self.scripts.folder;
        self.scripts
            .saved
            .get_or_insert_with(|| list_saved(folder))
            .iter()
            .map(|s| (s.name.clone(), s.path.clone()))
            .collect()
    }

    /// Opens the command finder.
    pub(crate) fn open_finder(&mut self) {
        self.scripts.saved = None;
        self.scripts.find = Some(Finder {
            query: String::new(),
            chosen: 0,
            focus: true,
        });
    }

    /// Runs what the finder found.
    pub(crate) fn run_found(&mut self, ctx: &egui::Context, found: Found) {
        self.scripts.find = None;
        match found {
            Found::Command(id) => self.run_command(ctx, id),
            Found::Part(id) => self.insert_part(id),
            Found::Example(code) => {
                self.open_script_editor(None);
                if let Some(editor) = &mut self.scripts.editor {
                    editor.code = code.to_owned();
                }
            }
            Found::Script(path) => match std::fs::read_to_string(&path) {
                Ok(code) => {
                    let name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.scripts.editor = Some(Editor::new(name, code, None));
                    self.start_script(After::Document);
                }
                Err(e) => self
                    .notices
                    .push(format!("{}: {e}", self.tr.tr("script-not-read"))),
            },
        }
    }

    /// The command finder at the top of the window.
    pub(crate) fn command_finder(&mut self, ctx: &egui::Context) {
        if self.scripts.find.is_none() {
            return;
        }
        if self.scripts.saved.is_none() {
            self.scripts.saved = Some(list_saved(&self.scripts.folder));
        }
        let palette = self.palette(ctx);
        let saved = self.scripts.saved.clone().unwrap_or_default();
        let keys: std::collections::HashMap<CommandId, String> = shapeit_commands::COMMANDS
            .iter()
            .filter_map(|c| {
                let s = self.shortcut(c.id)?;
                Some((c.id, s.label_in(cfg!(target_os = "macos"), &self.layout)))
            })
            .collect();
        let Some(finder) = &mut self.scripts.find else {
            return;
        };
        let list = found(&self.tr, &saved, &finder.query);
        // The click that opened the finder is still there on its first frame.
        let opening = finder.focus;
        let (down, up, enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if down && finder.chosen + 1 < list.len() {
            finder.chosen += 1;
        }
        if up {
            finder.chosen = finder.chosen.saturating_sub(1);
        }
        finder.chosen = finder.chosen.min(list.len().saturating_sub(1));
        let mut pick = enter
            .then(|| list.get(finder.chosen).map(|f| f.2.clone()))
            .flatten();
        let screen = ctx.content_rect();
        let width = 480.0_f32.min(screen.width() - 32.0);
        let mut outside = false;
        let area = egui::Area::new(egui::Id::unique("command-finder"))
            .fixed_pos(pos2(screen.center().x - width / 2.0, screen.top() + 72.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut finder.query)
                                .hint_text(self.tr.tr("finder-hint"))
                                .desired_width(f32::INFINITY)
                                .font(egui::TextStyle::Heading),
                        );
                        field.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                self.tr.tr("cmd-find-command"),
                            )
                        });
                        if finder.focus {
                            field.request_focus();
                            finder.focus = false;
                        }
                        if field.changed() {
                            finder.chosen = 0;
                        }
                        // The list follows the choice only when the keys or
                        // the words move it: followed on every frame, it could
                        // not be scrolled away from.
                        let follow = opening || down || up || field.changed();
                        ui.add_space(6.0);
                        if list.is_empty() {
                            ui.label(
                                RichText::new(self.tr.tr("finder-nothing"))
                                    .color(palette.text_muted),
                            );
                        }
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                for (n, (label, hint, what)) in list.iter().enumerate() {
                                    let chosen = n == finder.chosen;
                                    let shortcut = match what {
                                        Found::Command(id) => {
                                            keys.get(id).cloned().unwrap_or_default()
                                        }
                                        _ => String::new(),
                                    };
                                    let (rect, response) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 30.0),
                                        egui::Sense::click(),
                                    );
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
                                    });
                                    if chosen && follow {
                                        ui.scroll_to_rect(rect, None);
                                    }
                                    let fill = if chosen {
                                        palette.accent.gamma_multiply(0.22)
                                    } else if response.hovered() {
                                        palette.surface_sunken
                                    } else {
                                        palette.surface.gamma_multiply(0.0)
                                    };
                                    ui.painter().rect_filled(rect, 6.0, fill);
                                    let text = ui.painter().layout_no_wrap(
                                        label.clone(),
                                        egui::FontId::proportional(14.0),
                                        palette.text,
                                    );
                                    ui.painter().galley(
                                        pos2(
                                            rect.left() + 10.0,
                                            rect.center().y - text.size().y / 2.0,
                                        ),
                                        text,
                                        palette.text,
                                    );
                                    let right = format!(
                                        "{hint}{}{shortcut}",
                                        if shortcut.is_empty() { "" } else { "   " }
                                    );
                                    let text = ui.painter().layout_no_wrap(
                                        right,
                                        egui::FontId::proportional(12.0),
                                        palette.text_muted,
                                    );
                                    ui.painter().galley(
                                        pos2(
                                            rect.right() - 10.0 - text.size().x,
                                            rect.center().y - text.size().y / 2.0,
                                        ),
                                        text,
                                        palette.text_muted,
                                    );
                                    if response.clicked() {
                                        pick = Some(what.clone());
                                    }
                                }
                            });
                    });
            });
        if !opening
            && ctx.input(|i| i.pointer.any_click())
            && !ctx
                .pointer_interact_pos()
                .is_some_and(|p| area.response.rect.contains(p))
        {
            outside = true;
        }
        if let Some(what) = pick {
            self.run_found(ctx, what);
        } else if escape || outside {
            self.scripts.find = None;
        }
    }
}

#[cfg(test)]
mod finder_tests {
    use super::*;

    #[test]
    fn a_pattern_is_found_by_the_way_it_goes() {
        let tr = Localizer::new(shapeit_i18n::Language::Russian);
        for query in ["вдоль", "по кругу", "в ряд"] {
            let hit = found(&tr, &[], query)
                .iter()
                .any(|f| matches!(f.2, Found::Command(CommandId::Pattern)));
            assert!(hit, "{query}");
        }
    }
}
