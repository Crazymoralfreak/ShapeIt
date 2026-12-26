//! Running the command line of a slicer the person installed: ShapeIt does
//! not slice by itself.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slicer {
    Prusa,
    Orca,
}

/// What to slice and how.
#[derive(Clone, Debug)]
pub struct SliceJob {
    pub slicer: Slicer,
    /// The slicer's program.
    pub program: PathBuf,
    /// Its settings: an .ini of PrusaSlicer, or the machine and process
    /// .json of OrcaSlicer.
    pub profiles: Vec<PathBuf>,
    /// The filament .json of OrcaSlicer.
    pub filament: Option<PathBuf>,
    pub model: PathBuf,
    /// The G-code to write (Prusa) or the folder for it (Orca).
    pub output: PathBuf,
}

impl SliceJob {
    fn arguments(&self) -> Vec<std::ffi::OsString> {
        let mut args: Vec<std::ffi::OsString> = Vec::new();
        match self.slicer {
            Slicer::Prusa => {
                args.push("--export-gcode".into());
                for p in &self.profiles {
                    args.push("--load".into());
                    args.push(p.into());
                }
                args.push("-o".into());
                args.push(self.output.clone().into());
            }
            Slicer::Orca => {
                args.push("--slice".into());
                args.push("0".into());
                if !self.profiles.is_empty() {
                    args.push("--load-settings".into());
                    let joined: Vec<String> = self
                        .profiles
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect();
                    args.push(joined.join(";").into());
                }
                if let Some(f) = &self.filament {
                    args.push("--load-filaments".into());
                    args.push(f.into());
                }
                args.push("--outputdir".into());
                args.push(self.output.clone().into());
            }
        }
        args.push(self.model.clone().into());
        args
    }
}

/// Runs the slicer, at most `limit`.
pub fn slice(job: &SliceJob, limit: Duration) -> Result<(), Error> {
    let mut command = Command::new(&job.program);
    command.args(job.arguments());
    command.stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| Error::Slicer(format!("cannot start it: {e}")))?;
    // Read the errors on a thread so a full pipe cannot stall the slicer.
    let errors = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = std::io::Read::read_to_end(&mut pipe, &mut text);
            String::from_utf8_lossy(&text).into_owned()
        })
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Slicer("it took too long".into()));
            }
            Err(e) => return Err(Error::Slicer(e.to_string())),
        }
    };
    if status.success() {
        return Ok(());
    }
    let text = errors.and_then(|t| t.join().ok()).unwrap_or_default();
    let tail: Vec<&str> = text.lines().rev().take(3).collect();
    Err(Error::Slicer(format!(
        "{status}: {}",
        tail.into_iter().rev().collect::<Vec<_>>().join(" ")
    )))
}

/// The slicers found in their usual places.
pub fn find_slicers() -> Vec<(Slicer, PathBuf)> {
    let mut candidates: Vec<(Slicer, PathBuf)> = Vec::new();
    for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
    {
        candidates.push((
            Slicer::Prusa,
            root.join("Prusa3D/PrusaSlicer/prusa-slicer-console.exe"),
        ));
        candidates.push((Slicer::Orca, root.join("OrcaSlicer/orca-slicer.exe")));
    }
    for path in [
        "/usr/bin/prusa-slicer",
        "/usr/local/bin/prusa-slicer",
        "/Applications/PrusaSlicer.app/Contents/MacOS/PrusaSlicer",
    ] {
        candidates.push((Slicer::Prusa, PathBuf::from(path)));
    }
    for path in [
        "/usr/bin/orca-slicer",
        "/Applications/OrcaSlicer.app/Contents/MacOS/OrcaSlicer",
    ] {
        candidates.push((Slicer::Orca, PathBuf::from(path)));
    }
    candidates.retain(|(_, p)| Path::new(p).is_file());
    candidates.dedup();
    candidates
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn job(slicer: Slicer) -> SliceJob {
        SliceJob {
            slicer,
            program: "nothing-here".into(),
            profiles: vec!["a.ini".into(), "b.ini".into()],
            filament: Some("f.json".into()),
            model: "m.3mf".into(),
            output: "out".into(),
        }
    }

    #[test]
    fn each_slicer_gets_its_arguments() {
        let prusa: Vec<String> = job(Slicer::Prusa)
            .arguments()
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            prusa,
            [
                "--export-gcode",
                "--load",
                "a.ini",
                "--load",
                "b.ini",
                "-o",
                "out",
                "m.3mf"
            ]
        );
        let orca: Vec<String> = job(Slicer::Orca)
            .arguments()
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(orca.contains(&"a.ini;b.ini".to_owned()));
        assert_eq!(orca.last().unwrap(), "m.3mf");
    }

    #[test]
    fn a_missing_slicer_is_an_error() {
        let e = slice(&job(Slicer::Prusa), Duration::from_secs(1));
        assert!(matches!(e, Err(Error::Slicer(_))));
    }
}
