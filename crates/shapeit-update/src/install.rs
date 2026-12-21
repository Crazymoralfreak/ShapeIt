//! Applying a downloaded, verified update.
//!
//! How a copy was installed is read from where it lives: the NSIS
//! installer leaves `uninstall.exe` next to the program, a macOS copy sits
//! in a `.app` bundle, an AppImage sets `APPIMAGE`, a `.deb` puts the
//! program under `/usr`. Anything else — the portable archive, a build from
//! source — never replaces itself; it only reports that a new version is out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The uninstaller the NSIS installer puts next to the program.
pub const NSIS_UNINSTALLER: &str = "uninstall.exe";

/// How this copy of ShapeIt was installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallKind {
    /// The NSIS installer on Windows: the update is the next installer, run
    /// silently; it starts ShapeIt again when done.
    Nsis,
    /// An application bundle on macOS: the update is a `.app.tar.gz` that
    /// replaces the bundle.
    MacApp,
    /// An AppImage on Linux: the update replaces the file.
    AppImage,
    /// A `.deb` package: updated by the package manager, so only reported.
    Deb,
    /// Portable archive or a build from source: only reported.
    Unmanaged,
}

impl InstallKind {
    /// The kind of the copy whose executable is `exe`.
    pub fn detect(exe: &Path) -> Self {
        Self::detect_with(exe, std::env::var_os("APPIMAGE").is_some())
    }

    fn detect_with(exe: &Path, appimage: bool) -> Self {
        if appimage {
            return InstallKind::AppImage;
        }
        let Some(dir) = exe.parent() else {
            return InstallKind::Unmanaged;
        };
        if dir.join(NSIS_UNINSTALLER).is_file() {
            InstallKind::Nsis
        } else if app_bundle(exe).is_some() {
            InstallKind::MacApp
        } else if exe.starts_with("/usr") {
            InstallKind::Deb
        } else {
            InstallKind::Unmanaged
        }
    }

    /// Whether this copy checks for updates on its own and installs them.
    pub fn self_updating(self) -> bool {
        matches!(
            self,
            InstallKind::Nsis | InstallKind::MacApp | InstallKind::AppImage
        )
    }
}

/// Installs `data`, the verified update file, for a copy of `kind` whose
/// executable is `exe`. On success the caller closes the window: the new
/// version starts by itself (Windows) or is started by the caller with
/// [`restart`].
pub fn apply(kind: InstallKind, exe: &Path, data: &[u8]) -> io::Result<()> {
    match kind {
        InstallKind::Nsis => {
            let setup = std::env::temp_dir().join("ShapeIt-update-setup.exe");
            fs::write(&setup, data)?;
            run_installer_then(&setup, exe)
        }
        InstallKind::MacApp => {
            let bundle =
                app_bundle(exe).ok_or_else(|| io::Error::other("not inside a .app bundle"))?;
            replace_bundle(&bundle, data)
        }
        InstallKind::AppImage => {
            let target = std::env::var_os("APPIMAGE")
                .map(PathBuf::from)
                .ok_or_else(|| io::Error::other("APPIMAGE is not set"))?;
            replace_file(&target, data)
        }
        InstallKind::Deb | InstallKind::Unmanaged => Err(io::Error::other(
            "this copy is updated by downloading the new version",
        )),
    }
}

/// Runs the installer with a progress window and no questions (`/P`), then
/// starts the program again. `cmd` waits for the installer; this process
/// closes meanwhile so its files can be replaced.
#[cfg(windows)]
fn run_installer_then(setup: &Path, exe: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Windows paths cannot contain quotes, so quoting them is enough; /S
    // makes cmd strip only the outermost pair.
    let line = format!(
        "/S /C \"\"{}\" /P && start \"\" \"{}\"\"",
        setup.display(),
        exe.display()
    );
    Command::new("cmd")
        .raw_arg(line)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
}

#[cfg(not(windows))]
fn run_installer_then(_setup: &Path, _exe: &Path) -> io::Result<()> {
    Err(io::Error::other("an NSIS installer runs only on Windows"))
}

/// Starts the program at `exe` again, detached from this process.
pub fn restart(exe: &Path) -> io::Result<()> {
    Command::new(exe).spawn().map(|_| ())
}

/// `…/ShapeIt.app` for an executable at `…/ShapeIt.app/Contents/MacOS/x`.
pub fn app_bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// Unpacks a `.app.tar.gz` next to `bundle` and swaps it in; the old bundle
/// is kept until the new one is in place.
pub fn replace_bundle(bundle: &Path, data: &[u8]) -> io::Result<()> {
    let parent = bundle
        .parent()
        .ok_or_else(|| io::Error::other("the bundle has no parent folder"))?;
    let staging = parent.join(".ShapeIt-update");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(data));
    archive.unpack(&staging)?;
    let new_bundle = fs::read_dir(&staging)?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or_else(|| io::Error::other("the archive has no .app bundle"))?;
    let old = parent.join(".ShapeIt-old.app");
    if old.exists() {
        fs::remove_dir_all(&old)?;
    }
    fs::rename(bundle, &old)?;
    if let Err(e) = fs::rename(&new_bundle, bundle) {
        // Put the old bundle back so the program still starts.
        let _ = fs::rename(&old, bundle);
        return Err(e);
    }
    let _ = fs::remove_dir_all(&old);
    let _ = fs::remove_dir_all(&staging);
    Ok(())
}

/// Writes `data` next to `target` and renames it over `target`, keeping the
/// permissions of the old file.
pub fn replace_file(target: &Path, data: &[u8]) -> io::Result<()> {
    let temporary = target.with_extension("update");
    fs::write(&temporary, data)?;
    if let Ok(meta) = fs::metadata(target) {
        fs::set_permissions(&temporary, meta.permissions())?;
    }
    fs::rename(&temporary, target)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn kind_comes_from_where_the_copy_lives() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("shapeit.exe");
        assert_eq!(
            InstallKind::detect_with(&exe, false),
            InstallKind::Unmanaged
        );
        assert_eq!(InstallKind::detect_with(&exe, true), InstallKind::AppImage);
        fs::write(dir.path().join(NSIS_UNINSTALLER), "").unwrap();
        assert_eq!(InstallKind::detect_with(&exe, false), InstallKind::Nsis);
        let mac = Path::new("/Applications/ShapeIt.app/Contents/MacOS/shapeit");
        assert_eq!(InstallKind::detect_with(mac, false), InstallKind::MacApp);
        let deb = Path::new("/usr/bin/shapeit");
        assert_eq!(InstallKind::detect_with(deb, false), InstallKind::Deb);
        assert!(!InstallKind::Deb.self_updating());
    }

    #[test]
    fn bundle_of_an_executable() {
        let exe = Path::new("/Applications/ShapeIt.app/Contents/MacOS/shapeit");
        assert_eq!(
            app_bundle(exe),
            Some(PathBuf::from("/Applications/ShapeIt.app"))
        );
        assert_eq!(app_bundle(Path::new("/usr/bin/shapeit")), None);
    }

    #[test]
    fn a_bundle_is_replaced_from_an_archive() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Мои программы").join("ShapeIt.app");
        fs::create_dir_all(bundle.join("Contents")).unwrap();
        fs::write(bundle.join("Contents/version"), "1").unwrap();

        let mut tarball = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut tarball, flate2::Compression::fast());
            let mut builder = tar::Builder::new(gz);
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, "ShapeIt.app/Contents/version", &b"2"[..])
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        replace_bundle(&bundle, &tarball).unwrap();
        assert_eq!(
            fs::read_to_string(bundle.join("Contents/version")).unwrap(),
            "2"
        );
        assert!(!dir.path().join("Мои программы/.ShapeIt-old.app").exists());
    }

    #[test]
    fn a_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("ShapeIt.AppImage");
        fs::write(&target, "old").unwrap();
        replace_file(&target, b"new").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
    }
}
