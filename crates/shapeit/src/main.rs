//! The `shapeit` executable: the window without arguments, a command line
//! tool with a subcommand.

// No console window behind the application on Windows; subcommands attach
// to the console they were started from.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use shapeit_i18n::Localizer;

#[derive(Parser)]
#[command(name = "shapeit", version, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// A .shapeit file to open in the window.
    #[arg(value_name = "FILE")]
    file: Option<std::path::PathBuf>,
    /// Help text comes from the .ftl files, see `localized_cli`.
    #[arg(long, global = true)]
    software_render: bool,
    /// For CI: measure start and idle, write them to this file, close.
    #[arg(long, hide = true, value_name = "FILE")]
    measure: Option<std::path::PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    // Help texts come from the .ftl files, see `localized_cli`.
    Mcp {
        /// The .shapeit file to work on; made if there is none.
        file: Option<std::path::PathBuf>,
    },
    Serve {
        file: Option<std::path::PathBuf>,
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
    Run,
    Info {
        file: std::path::PathBuf,
        #[arg(long)]
        json: bool,
    },
    Regen {
        file: std::path::PathBuf,
        #[arg(long)]
        json: bool,
    },
    Export {
        file: std::path::PathBuf,
        out: std::path::PathBuf,
        #[arg(long, default_value_t = shapeit_mcp::files::EXPORT_TOLERANCE)]
        tolerance: f64,
    },
    FromDrawing {
        file: std::path::PathBuf,
        out: std::path::PathBuf,
        #[arg(long)]
        depth: Option<f64>,
    },
    Diff {
        before: std::path::PathBuf,
        after: std::path::PathBuf,
        #[arg(long)]
        json: bool,
    },
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Command::Mcp { .. } => "mcp",
            Command::Serve { .. } => "serve",
            Command::Run => "run",
            Command::Info { .. } => "info",
            Command::Regen { .. } => "regen",
            Command::Export { .. } => "export",
            Command::Diff { .. } => "diff",
            Command::FromDrawing { .. } => "from-drawing",
        }
    }
}

fn main() -> ExitCode {
    let started = std::time::Instant::now();
    // `mcp` talks over the pipes its client gave it; attaching to a console
    // could take them away.
    let first = std::env::args_os().nth(1);
    if first.is_some() && first.as_deref() != Some(std::ffi::OsStr::new("mcp")) {
        attach_parent_console();
    }
    let paths = shapeit_settings::Paths::detect().ok();
    let (settings, load_notice) = match &paths {
        Some(p) => shapeit_settings::load(&p.settings_file()),
        None => (shapeit_settings::Settings::default(), None),
    };
    let tr = Localizer::new(shapeit_app::language_of(&settings));
    let cli = match localized_cli(&tr).try_get_matches() {
        Ok(matches) => Cli::from_arg_matches(&matches),
        Err(e) => Err(e),
    };
    let cli = match cli {
        Ok(cli) => cli,
        // Help and version also arrive here; clap prints them and picks the
        // exit code.
        Err(e) => e.exit(),
    };

    match cli.command {
        None => match shapeit_app::run(shapeit_app::Startup {
            paths,
            settings,
            load_notice,
            software_render: cli.software_render,
            measure: cli
                .measure
                .map(|out| shapeit_app::measure::Measure { out, started }),
            assets: shapeit_app::locate_assets(),
            open: cli.file,
        }) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!(
                    "{}\n{}",
                    tr.tr_args("error-window", &[("reason", &error.to_string())]),
                    tr.tr("error-window-next")
                );
                ExitCode::FAILURE
            }
        },
        Some(Command::Serve { file, port }) => {
            let startup = shapeit_app::Startup {
                paths,
                settings,
                load_notice,
                software_render: cli.software_render,
                measure: None,
                assets: shapeit_app::locate_assets(),
                open: None,
            };
            let options = shapeit_app::serve::ServeOptions {
                port,
                file,
                software_render: cli.software_render,
            };
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let result = shapeit_app::serve::serve(startup, options, stop, |serving| {
                println!(
                    "{}",
                    tr.tr_args("cli-serve-ready", &[("url", &serving.url)])
                );
                println!("{}", tr.tr("cli-serve-ready-next"));
            });
            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(reason) => {
                    eprintln!("{}", tr.tr_args("cli-serve-failed", &[("reason", &reason)]));
                    ExitCode::FAILURE
                }
            }
        }
        Some(Command::Mcp { file }) => {
            shapeit_document::blanks::set_folder(
                shapeit_settings::Paths::detect()
                    .ok()
                    .map(|p| p.blanks_dir()),
            );
            // Without a file, work on the open window if there is one.
            if file.is_none()
                && let Ok(paths) = shapeit_settings::Paths::detect()
                && let Some((_, stream)) =
                    shapeit_mcp::live::find_window(&shapeit_mcp::live::sessions_dir(&paths.data))
            {
                let stdin = std::io::BufReader::new(std::io::stdin());
                let stdout = std::io::stdout().lock();
                return match shapeit_mcp::live::relay(stream, stdin, stdout) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!(
                            "{}",
                            tr.tr_args("cli-mcp-failed", &[("reason", &error.to_string())])
                        );
                        ExitCode::FAILURE
                    }
                };
            }
            let server = match file {
                None => shapeit_mcp::Server::new(),
                Some(file) => match shapeit_mcp::Server::with_file(&file) {
                    Ok(server) => server,
                    Err(reason) => {
                        eprintln!("{}", tr.tr_args("cli-mcp-failed", &[("reason", &reason)]));
                        return ExitCode::FAILURE;
                    }
                },
            };
            let stdin = std::io::stdin().lock();
            let stdout = std::io::stdout().lock();
            match shapeit_mcp::serve(server, stdin, stdout) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!(
                        "{}",
                        tr.tr_args("cli-mcp-failed", &[("reason", &error.to_string())])
                    );
                    ExitCode::FAILURE
                }
            }
        }
        Some(Command::Info { file, json }) => info(&tr, &file, json, false),
        Some(Command::FromDrawing { file, out, depth }) => from_drawing(&tr, &file, &out, depth),
        Some(Command::Regen { file, json }) => info(&tr, &file, json, true),
        Some(Command::Export {
            file,
            out,
            tolerance,
        }) => export(&tr, &file, &out, tolerance),
        Some(Command::Diff {
            before,
            after,
            json,
        }) => diff(&tr, &before, &after, json),
        Some(command) => {
            eprintln!(
                "{}\n{}",
                tr.tr_args("cli-not-yet", &[("command", command.name())]),
                tr.tr("cli-not-yet-next")
            );
            ExitCode::from(2)
        }
    }
}

/// `shapeit from-drawing`: a new document with the part of a drawing. An
/// existing file is not written over.
fn from_drawing(
    tr: &Localizer,
    file: &std::path::Path,
    out: &std::path::Path,
    depth: Option<f64>,
) -> ExitCode {
    use shapeit_reconstruct::{Failed, Options, build, read_file};
    let fail = |reason: &str| {
        eprintln!("{}", tr.tr_args("cli-file-error", &[("reason", reason)]));
        ExitCode::FAILURE
    };
    if out.exists() {
        return fail(&tr.tr("cli-from-drawing-exists"));
    }
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) => return fail(&e.to_string()),
    };
    let options = Options { front: None, depth };
    let part = read_file(&bytes).and_then(|r| build(&r, &options).map_err(Failed::Refused));
    let part = match part {
        Ok(part) => part,
        Err(Failed::File(why)) => return fail(&why),
        Err(Failed::Refused(r)) => return fail(r.explain()),
    };
    let mut document = shapeit_document::Document::default();
    let steps = part.apply(&mut document).len();
    if let Err(e) = shapeit_document::file::save(&document, out) {
        return fail(&format!("{e:?}"));
    }
    for f in &part.read {
        let args = [("what", f.code), ("value", f.value.as_str())];
        println!("{}", tr.tr_args("cli-from-drawing-read", &args));
    }
    for f in &part.guessed {
        let args = [("what", f.code), ("value", f.value.as_str())];
        println!("{}", tr.tr_args("cli-from-drawing-assumed", &args));
    }
    println!(
        "{}",
        tr.tr_args(
            "cli-from-drawing-done",
            &[
                ("file", &out.display().to_string()),
                ("steps", &steps.to_string())
            ],
        )
    );
    ExitCode::SUCCESS
}

/// The command line with help texts in the language of the interface.
fn localized_cli(tr: &Localizer) -> clap::Command {
    Cli::command()
        .about(tr.tr("cli-about"))
        .mut_subcommand("mcp", |c| {
            c.about(tr.tr("cli-mcp"))
                .mut_arg("file", |a| a.help(tr.tr("cli-mcp-file")))
        })
        .mut_subcommand("serve", |c| {
            c.about(tr.tr("cli-serve"))
                .mut_arg("file", |a| a.help(tr.tr("cli-serve-file")))
                .mut_arg("port", |a| a.help(tr.tr("cli-serve-port")))
        })
        .mut_subcommand("run", |c| c.about(tr.tr("cli-run")))
        .mut_subcommand("info", |c| {
            c.about(tr.tr("cli-info"))
                .mut_arg("file", |a| a.help(tr.tr("cli-arg-file")))
                .mut_arg("json", |a| a.help(tr.tr("cli-arg-json")))
        })
        .mut_subcommand("regen", |c| {
            c.about(tr.tr("cli-regen"))
                .mut_arg("file", |a| a.help(tr.tr("cli-arg-file")))
                .mut_arg("json", |a| a.help(tr.tr("cli-arg-json")))
        })
        .mut_subcommand("export", |c| {
            c.about(tr.tr("cli-export"))
                .mut_arg("file", |a| a.help(tr.tr("cli-arg-file")))
                .mut_arg("out", |a| a.help(tr.tr("cli-arg-out")))
                .mut_arg("tolerance", |a| a.help(tr.tr("cli-arg-tolerance")))
        })
        .mut_subcommand("from-drawing", |c| {
            c.about(tr.tr("cli-from-drawing"))
                .mut_arg("file", |a| a.help(tr.tr("cli-from-drawing-file")))
                .mut_arg("out", |a| a.help(tr.tr("cli-from-drawing-out")))
                .mut_arg("depth", |a| a.help(tr.tr("cli-from-drawing-depth")))
        })
        .mut_subcommand("diff", |c| {
            c.about(tr.tr("cli-diff"))
                .mut_arg("before", |a| a.help(tr.tr("cli-diff-before")))
                .mut_arg("after", |a| a.help(tr.tr("cli-diff-after")))
                .mut_arg("json", |a| a.help(tr.tr("cli-arg-json")))
        })
        .mut_arg("software_render", |a| a.help(tr.tr("cli-software-render")))
        .mut_arg("file", |a| a.help(tr.tr("cli-open-file")))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: AttachConsole has no preconditions; failure (no parent console)
    // only means output goes nowhere, as for any GUI program.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

/// `shapeit info` and, with `regen`, an exit code of 1 if a step failed.
fn info(tr: &Localizer, file: &std::path::Path, json: bool, regen: bool) -> ExitCode {
    let info = match shapeit_mcp::files::info(file) {
        Ok(info) => info,
        Err(reason) => {
            eprintln!("{}", tr.tr_args("cli-file-error", &[("reason", &reason)]));
            return ExitCode::FAILURE;
        }
    };
    if json {
        match serde_json::to_string_pretty(&info) {
            Ok(text) => println!("{text}"),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        println!(
            "{}",
            tr.tr_args(
                "cli-info-head",
                &[
                    ("file", &info.file),
                    ("steps", &info.steps.to_string()),
                    ("bodies", &info.bodies.len().to_string()),
                ],
            )
        );
        if let Some(newer) = &info.written_by_newer {
            println!("{}", tr.tr_args("cli-info-newer", &[("version", newer)]));
        }
        for b in &info.bodies {
            println!(
                "  {}",
                tr.tr_args(
                    "cli-info-body",
                    &[
                        ("id", &b.id),
                        ("name", &b.name),
                        ("volume", &b.volume.to_string()),
                        ("faces", &b.faces.to_string()),
                    ],
                )
            );
        }
        for f in &info.failed_steps {
            println!(
                "  {}",
                tr.tr_args(
                    "cli-info-failed",
                    &[
                        ("step", &f.step),
                        ("message", &tr.tr(f.message_key)),
                        ("hint", &tr.tr(f.hint_key)),
                        ("reason", &f.reason),
                    ],
                )
            );
        }
        if regen && info.failed_steps.is_empty() {
            println!("{}", tr.tr("cli-regen-ok"));
        }
    }
    if regen && !info.failed_steps.is_empty() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `shapeit export`: the format by the extension of `out`.
fn export(
    tr: &Localizer,
    file: &std::path::Path,
    out: &std::path::Path,
    tolerance: f64,
) -> ExitCode {
    let known = shapeit_io::Format::of_path(out).is_some_and(|f| {
        shapeit_io::Format::EXPORT.contains(&f) || shapeit_io::Format::SKETCH_EXPORT.contains(&f)
    });
    if !known {
        eprintln!("{}", tr.tr("cli-export-formats"));
        return ExitCode::from(2);
    }
    if !(tolerance.is_finite() && tolerance >= 0.001) {
        eprintln!("{}", tr.tr("cli-export-tolerance"));
        return ExitCode::from(2);
    }
    match shapeit_mcp::files::export(file, out, tolerance) {
        Ok(written) => {
            println!(
                "{}",
                tr.tr_args(
                    "cli-export-done",
                    &[
                        ("file", &out.display().to_string()),
                        ("items", &written.items.to_string()),
                        ("bytes", &written.bytes.to_string()),
                    ],
                )
            );
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("{}", tr.tr_args("cli-file-error", &[("reason", &reason)]));
            ExitCode::FAILURE
        }
    }
}

/// `shapeit diff`: exit code 0 when nothing differs, 1 when something does.
fn diff(tr: &Localizer, before: &std::path::Path, after: &std::path::Path, json: bool) -> ExitCode {
    let rows = match shapeit_mcp::diff::diff(before, after) {
        Ok(rows) => rows,
        Err(reason) => {
            eprintln!("{}", tr.tr_args("cli-file-error", &[("reason", &reason)]));
            return ExitCode::from(2);
        }
    };
    use shapeit_mcp::diff::Change;
    let differs = rows.iter().any(|r| r.change != Change::Same);
    if json {
        match serde_json::to_string_pretty(&rows) {
            Ok(text) => println!("{text}"),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        }
    } else {
        for r in &rows {
            let name = r
                .after
                .clone()
                .or_else(|| r.before.clone())
                .unwrap_or_default();
            let line = match &r.change {
                Change::Same => tr.tr_args("diff-same", &[("name", &name)]),
                Change::Moved { by } => tr.tr_args(
                    "diff-moved",
                    &[
                        ("name", &name),
                        ("by", &format!("{}, {}, {}", by[0], by[1], by[2])),
                    ],
                ),
                Change::Changed {
                    volume_before,
                    volume_after,
                    faces_added,
                    faces_changed,
                    faces_removed,
                } => tr.tr_args(
                    "diff-changed",
                    &[
                        ("name", &name),
                        ("before", &volume_before.to_string()),
                        ("after", &volume_after.to_string()),
                        ("added", &faces_added.to_string()),
                        ("changed", &faces_changed.to_string()),
                        ("removed", &faces_removed.to_string()),
                    ],
                ),
                Change::Added => tr.tr_args("diff-added", &[("name", &name)]),
                Change::Removed => tr.tr_args("diff-removed", &[("name", &name)]),
            };
            println!("{line}");
        }
        if !differs {
            println!("{}", tr.tr("diff-none"));
        }
    }
    if differs {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
