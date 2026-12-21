//! The `shapeit` executable: the window without arguments, a command line
//! tool with a subcommand.

// No console window behind the application on Windows; subcommands attach
// to the console they were started from.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use shapeit_i18n::{Language, Localizer};

#[derive(Parser)]
#[command(name = "shapeit", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Local MCP server for AI agents.
    Mcp,
    /// The window in a browser, for tests and remote viewing.
    Serve,
    /// Run a batch of commands.
    Run,
    /// Export a document.
    Export,
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Command::Mcp => "mcp",
            Command::Serve => "serve",
            Command::Run => "run",
            Command::Export => "export",
        }
    }
}

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        attach_parent_console();
    }
    let cli = Cli::parse();
    let language = Language::from_system();
    let tr = Localizer::new(language);

    match cli.command {
        None => match shapeit_app::run(language) {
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
