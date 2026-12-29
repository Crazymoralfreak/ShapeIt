//! The live session of an open window: how `shapeit mcp` finds the window
//! and talks to it.
//!
//! The window listens on `127.0.0.1` only, on a port the system picks, and
//! writes a session file `<data>/sessions/<pid>.json` with the port and a
//! one-time secret. The file lives as long as the window; only the user
//! can read the folder. A client sends the secret as its first line, then
//! JSON-RPC lines as on stdin. The secret never goes to logs or dumps.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// What the session file holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFile {
    pub pid: u32,
    pub port: u16,
    pub secret: String,
    /// The window's document, for the user to tell windows apart.
    pub document: String,
}

impl std::fmt::Display for SessionFile {
    // Never prints the secret.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "window {} ({}) on port {}",
            self.pid, self.document, self.port
        )
    }
}

/// The folder of session files under the data folder.
pub fn sessions_dir(data: &Path) -> PathBuf {
    data.join("sessions")
}

/// A new secret: 32 random bytes as hex.
pub fn new_secret() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Writes the session file of this process; only the user may read it.
pub fn write_session(dir: &Path, file: &SessionFile) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    restrict(dir)?;
    let path = dir.join(format!("{}.json", file.pid));
    let text = serde_json::to_string(file).map_err(std::io::Error::other)?;
    let partial = path.with_extension("json.part");
    std::fs::write(&partial, text)?;
    restrict(&partial)?;
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

#[cfg(unix)]
fn restrict(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if path.is_dir() { 0o700 } else { 0o600 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

/// On Windows the data folder is in the user's profile, which only the
/// user (and administrators) can read.
#[cfg(not(unix))]
fn restrict(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The session files in `dir`, newest first.
pub fn sessions(dir: &Path) -> Vec<(PathBuf, SessionFile)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(std::time::SystemTime, PathBuf, SessionFile)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let path = e.path();
            let text = std::fs::read_to_string(&path).ok()?;
            let file: SessionFile = serde_json::from_str(&text).ok()?;
            let time = e.metadata().and_then(|m| m.modified()).ok()?;
            Some((time, path, file))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, p, f)| (p, f)).collect()
}

/// Opens a connection to the window of `file` and sends its secret.
pub fn connect(file: &SessionFile) -> std::io::Result<TcpStream> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, file.port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
    stream.write_all(file.secret.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    Ok(stream)
}

/// The newest window that answers; session files of windows that are gone
/// are removed.
pub fn find_window(dir: &Path) -> Option<(SessionFile, TcpStream)> {
    for (path, file) in sessions(dir) {
        match connect(&file) {
            Ok(stream) => return Some((file, stream)),
            Err(_) => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    None
}

/// Relays lines between `input`/`output` and the window until either side
/// ends.
pub fn relay(
    stream: TcpStream,
    input: impl BufRead + Send + 'static,
    mut output: impl Write,
) -> std::io::Result<()> {
    let mut to_window = stream.try_clone()?;
    let sender = std::thread::spawn(move || -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            to_window.write_all(line.as_bytes())?;
            to_window.write_all(b"\n")?;
            to_window.flush()?;
        }
        to_window.shutdown(std::net::Shutdown::Write)
    });
    for line in BufReader::new(stream).lines() {
        let line = line?;
        output.write_all(line.as_bytes())?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    let _ = sender.join();
    Ok(())
}

/// Checks the first line a client sends against `secret`, in time that
/// does not depend on where they differ. Reads at most 128 bytes.
pub fn check_secret(reader: &mut impl BufRead, secret: &str) -> bool {
    let mut line = Vec::new();
    if reader.take(130).read_until(b'\n', &mut line).is_err() {
        return false;
    }
    while line.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
        line.pop();
    }
    same_secret(&line, secret.as_bytes())
}

/// Compares two secrets in time that does not depend on where they differ.
pub fn same_secret(given: &[u8], expected: &[u8]) -> bool {
    if given.len() != expected.len() {
        return false;
    }
    given
        .iter()
        .zip(expected)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_long_random_and_checked_exactly() {
        let a = new_secret().unwrap();
        let b = new_secret().unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert!(check_secret(&mut format!("{a}\n").as_bytes(), &a));
        assert!(check_secret(&mut format!("{a}\r\n").as_bytes(), &a));
        assert!(!check_secret(&mut format!("{b}\n").as_bytes(), &a));
        assert!(!check_secret(&mut format!("{a}x\n").as_bytes(), &a));
        assert!(!check_secret(&mut "\n".as_bytes(), &a));
    }

    #[test]
    fn the_session_file_never_prints_its_secret() {
        let file = SessionFile {
            pid: 7,
            port: 4000,
            secret: "s3cr3t".into(),
            document: "part.shapeit".into(),
        };
        assert!(!file.to_string().contains("s3cr3t"));
        assert!(!format!("{file:?}").is_empty());
    }

    #[test]
    fn stale_session_files_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        // A port nothing listens on: bind one, then let it go.
        let port = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let file = SessionFile {
            pid: 1,
            port,
            secret: new_secret().unwrap(),
            document: "x".into(),
        };
        let path = write_session(dir.path(), &file).unwrap();
        assert_eq!(sessions(dir.path()).len(), 1);
        assert!(find_window(dir.path()).is_none());
        assert!(!path.exists());
    }
}
