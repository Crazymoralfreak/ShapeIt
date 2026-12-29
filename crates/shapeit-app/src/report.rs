//! "Report a problem" and crash notes. Nothing is ever sent: the report is
//! shown to the user, with folder and user names, keys and e-mail addresses
//! removed, to copy, save or paste into an issue (PRIVACY.md).

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui;
use shapeit_i18n::Localizer;
use shapeit_redact::Redactor;

/// Where new issues are filed; no data goes into the address.
pub const ISSUES_URL: &str = "https://github.com/Crazymoralfreak/ShapeIt/issues/new";

/// The folder crash notes are written to.
pub fn crash_dir(data: &Path) -> PathBuf {
    data.join("crashes")
}

/// Makes a panic leave a note in `dir` before the program ends. The note
/// is redacted when written, so it holds nothing private even if the user
/// shares the file itself.
pub fn install_crash_hook(dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let text = format!(
            "ShapeIt {} ({} {})\n{info}\n\n{backtrace}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
        );
        let text = Redactor::for_current_user().redact(&text);
        if fs::create_dir_all(&dir).is_ok() {
            let _ = fs::write(
                dir.join(format!("crash-{}.txt", crate::updates::now())),
                text,
            );
        }
        previous(info);
    }));
}

/// The newest crash note, with its time, if any.
pub fn latest_crash(dir: &Path) -> Option<(u64, String)> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let time = name
                .strip_prefix("crash-")?
                .strip_suffix(".txt")?
                .parse()
                .ok()?;
            Some((time, e.path()))
        })
        .max_by_key(|(t, _)| *t)
        .and_then(|(t, path)| fs::read_to_string(path).ok().map(|text| (t, text)))
}

/// Facts about this copy for the report.
pub struct Facts {
    pub install: String,
    pub software_render: bool,
    pub language: String,
    pub theme: String,
    pub crash: Option<String>,
    /// The end of the diagnostic log.
    pub log: Option<String>,
}

/// The text of the report, redacted.
pub fn report_text(facts: &Facts, redactor: &Redactor) -> String {
    let mut text = format!(
        "## What happened\n\n(Describe what you did and what you expected.)\n\n\
         ## ShapeIt\n\n\
         - Version: {}\n- System: {} {}\n- Installed as: {}\n\
         - Software rendering: {}\n- Language: {}\n- Theme: {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        facts.install,
        if facts.software_render { "yes" } else { "no" },
        facts.language,
        facts.theme,
    );
    if let Some(crash) = &facts.crash {
        text.push_str("\n## Last crash\n\n```\n");
        text.push_str(crash.trim());
        text.push_str("\n```\n");
    }
    if let Some(log) = &facts.log {
        text.push_str("\n## Diagnostics\n\n```\n");
        text.push_str(log.trim());
        text.push_str("\n```\n");
    }
    redactor.redact(&text)
}

pub struct ReportWindow {
    text: String,
    status: Option<String>,
}

impl ReportWindow {
    pub fn new(text: String) -> Self {
        Self { text, status: None }
    }

    /// Draws the window; returns `false` when it was closed.
    pub fn show(&mut self, ctx: &egui::Context, tr: &Localizer) -> bool {
        let mut open = true;
        crate::modal::window(ctx, tr.tr("report-title"), &mut open)
            .default_size([620.0, 480.0])
            .show(ctx, |ui| {
                ui.label(tr.tr("report-intro"));
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        let label = ui.label(tr.tr("report-text")).id;
                        ui.add(
                            egui::TextEdit::multiline(&mut self.text)
                                .code_editor()
                                .desired_width(f32::INFINITY),
                        )
                        .labelled_by(label);
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(tr.tr("report-copy")).clicked() {
                        ui.ctx().copy_text(self.text.clone());
                        self.status = Some(tr.tr("report-copied"));
                    }
                    if ui.button(tr.tr("report-save")).clicked() {
                        self.status = self.save(tr);
                    }
                    if ui.button(tr.tr("report-open-issues")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(ISSUES_URL));
                    }
                });
                if let Some(status) = &self.status {
                    ui.weak(status);
                }
            });
        open
    }

    fn save(&self, tr: &Localizer) -> Option<String> {
        let path = rfd::FileDialog::new()
            .add_filter(tr.tr("report-file-filter"), &["md", "txt"])
            .set_file_name("ShapeIt-report.md")
            .save_file()?;
        Some(match fs::write(&path, &self.text) {
            Ok(()) => tr.tr_args("report-saved", &[("path", &path.display().to_string())]),
            Err(e) => tr.tr_args("report-save-failed", &[("reason", &e.to_string())]),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_report_holds_no_private_paths() {
        let redactor = Redactor::new(Some(r"C:\Users\Ann".into()), Some("Ann".into()));
        let facts = Facts {
            install: "Nsis".into(),
            software_render: false,
            language: "ru".into(),
            theme: "dark".into(),
            crash: Some(
                r"panicked at C:\Users\Ann\src\x.rs key=sk-ant-0123456789abcdefghij".into(),
            ),
            log: Some(r"1 error step 2 model.hole: C:\Users\Ann\a".into()),
        };
        let text = report_text(&facts, &redactor);
        assert!(text.contains("## Diagnostics"));
        assert!(text.contains("~\\src\\x.rs"));
        assert!(!text.contains("Ann"));
        assert!(!text.contains("sk-ant"));
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn the_newest_crash_is_found() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("crash-10.txt"), "old").unwrap();
        fs::write(dir.path().join("crash-20.txt"), "new").unwrap();
        fs::write(dir.path().join("notes.txt"), "other").unwrap();
        assert_eq!(latest_crash(dir.path()), Some((20, "new".into())));
        assert_eq!(latest_crash(&dir.path().join("none")), None);
    }
}
