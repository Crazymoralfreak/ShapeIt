//! The `shapeit` executable: the window without arguments, a command line
//! tool with a subcommand.

// No console window behind the application on Windows; subcommands attach
// to the console they were started from.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use shapeit_i18n::Localizer;

#[derive(Parser)]
#[command(name = "shapeit", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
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
    Serve,
    Run,
    Export,
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Command::Mcp { .. } => "mcp",
            Command::Serve => "serve",
            Command::Run => "run",
            Command::Export => "export",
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
        Some(Command::Mcp { file }) => {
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

/// The command line with help texts in the language of the interface.
fn localized_cli(tr: &Localizer) -> clap::Command {
    Cli::command()
        .about(tr.tr("cli-about"))
        .mut_subcommand("mcp", |c| {
            c.about(tr.tr("cli-mcp"))
                .mut_arg("file", |a| a.help(tr.tr("cli-mcp-file")))
        })
        .mut_subcommand("serve", |c| c.about(tr.tr("cli-serve")))
        .mut_subcommand("run", |c| c.about(tr.tr("cli-run")))
        .mut_subcommand("export", |c| c.about(tr.tr("cli-export")))
        .mut_arg("software_render", |a| a.help(tr.tr("cli-software-render")))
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
