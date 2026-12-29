//! `.shapeit` files: a ZIP with `manifest.json` (format and schema) and
//! `document.json` (the steps). Written atomically next to the target and
//! renamed over it; the file it replaces is kept as `.bak`. Older schemas
//! are migrated on open; a newer one is refused with its number, so the
//! program can say "update ShapeIt to edit this file". `docs/FORMAT.md`
//! describes the format.

use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::model::{Document, SCHEMA};

/// The format name in the manifest.
pub const FORMAT: &str = "shapeit";
/// The largest `document.json` read, against hostile files (zip bombs).
const MAX_DOCUMENT: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    schema: u32,
    /// The program that wrote the file, for the problem report.
    #[serde(default)]
    application: String,
}

#[derive(Debug)]
pub enum FileError {
    Io(io::Error),
    /// Not a `.shapeit` file at all.
    NotShapeit(String),
    /// A `.shapeit` file that is damaged.
    Corrupt(String),
    /// Written by a newer ShapeIt.
    NewerSchema(u32),
    /// Another ShapeIt has the file open for writing.
    Locked,
}

impl FileError {
    /// Translation id of the message.
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Io(_) => "file-error-io",
            Self::NotShapeit(_) => "file-error-not-shapeit",
            Self::Corrupt(_) => "file-error-corrupt",
            Self::NewerSchema(_) => "file-error-newer",
            Self::Locked => "file-error-locked",
        }
    }
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::NotShapeit(why) => write!(f, "not a ShapeIt file: {why}"),
            Self::Corrupt(why) => write!(f, "damaged ShapeIt file: {why}"),
            Self::NewerSchema(schema) => write!(f, "schema {schema} is newer than {SCHEMA}"),
            Self::Locked => write!(f, "the file is open in another ShapeIt"),
        }
    }
}

impl std::error::Error for FileError {}

impl From<io::Error> for FileError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The entry holding what was built: see [`crate::regen::Model::snapshot`].
const CACHE: &str = "cache.bin";

/// The document as `.shapeit` bytes.
pub fn to_bytes(document: &Document) -> Result<Vec<u8>, FileError> {
    to_bytes_with(document, None)
}

/// The same with what was built, so that the file opens without building.
pub fn to_bytes_with(document: &Document, cache: Option<&[u8]>) -> Result<Vec<u8>, FileError> {
    let mut buffer = io::Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut buffer);
    let options = SimpleFileOptions::default();
    let manifest = Manifest {
        format: FORMAT.into(),
        schema: SCHEMA,
        application: format!("ShapeIt {}", env!("CARGO_PKG_VERSION")),
    };
    let corrupt = |e: zip::result::ZipError| FileError::Corrupt(e.to_string());
    zip.start_file("manifest.json", options).map_err(corrupt)?;
    zip.write_all(&json(&manifest)?)?;
    zip.start_file("document.json", options).map_err(corrupt)?;
    zip.write_all(&json(document)?)?;
    if let Some(cache) = cache {
        zip.start_file(CACHE, options).map_err(corrupt)?;
        zip.write_all(cache)?;
    }
    zip.finish().map_err(corrupt)?;
    Ok(buffer.into_inner())
}

fn json(value: &impl Serialize) -> Result<Vec<u8>, FileError> {
    serde_json::to_vec_pretty(value).map_err(|e| FileError::Corrupt(e.to_string()))
}

/// A file written by a newer ShapeIt, opened to look at only.
#[derive(Clone, Debug, PartialEq)]
pub struct Newer {
    pub schema: u32,
    /// The program that wrote it, such as "ShapeIt 1.2.0".
    pub application: String,
}

/// Reads a document from `.shapeit` bytes, migrating older schemas. A
/// newer schema is refused: see [`read_newer`].
pub fn from_reader(reader: impl Read + Seek) -> Result<Document, FileError> {
    read(reader, false).map(|(document, _)| document)
}

/// Reads a file of a newer schema as far as this version understands it,
/// to show and never to write back: parts this version does not know are
/// left out, and a step of an unknown kind makes it unreadable.
pub fn read_newer(reader: impl Read + Seek) -> Result<(Document, Newer), FileError> {
    match read(reader, true)? {
        (document, Some(newer)) => Ok((document, newer)),
        (_, None) => Err(FileError::Corrupt("not of a newer schema".into())),
    }
}

/// Opens a file of a newer schema with [`read_newer`].
pub fn load_newer(path: &Path) -> Result<(Document, Newer), FileError> {
    let file = fs::File::open(path)?;
    read_newer(io::BufReader::new(file))
}

fn read(reader: impl Read + Seek, newer_ok: bool) -> Result<(Document, Option<Newer>), FileError> {
    let mut zip = ZipArchive::new(reader).map_err(|e| FileError::NotShapeit(e.to_string()))?;
    let manifest: Manifest =
        serde_json::from_slice(&entry(&mut zip, "manifest.json", FileError::NotShapeit)?)
            .map_err(|e| FileError::NotShapeit(format!("manifest.json: {e}")))?;
    if manifest.format != FORMAT {
        return Err(FileError::NotShapeit(format!(
            "format {:?}",
            manifest.format
        )));
    }
    let newer = (manifest.schema > SCHEMA).then(|| Newer {
        schema: manifest.schema,
        application: manifest.application.clone(),
    });
    if newer.is_some() && !newer_ok {
        return Err(FileError::NewerSchema(manifest.schema));
    }
    let value: Value =
        serde_json::from_slice(&entry(&mut zip, "document.json", FileError::Corrupt)?)
            .map_err(|e| FileError::Corrupt(format!("document.json: {e}")))?;
    let value = if newer.is_some() {
        value
    } else {
        migrate(value, manifest.schema)?
    };
    let document: Document = serde_json::from_value(value)
        .map_err(|e| FileError::Corrupt(format!("document.json: {e}")))?;
    let mut document = document
        .checked()
        .map_err(|e| FileError::Corrupt(format!("document.json: {e}")))?;
    // Files from before copies kept their numbers.
    document.number_copies();
    Ok((document, newer))
}

fn entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    error: fn(String) -> FileError,
) -> Result<Vec<u8>, FileError> {
    let file = zip
        .by_name(name)
        .map_err(|e| error(format!("{name}: {e}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_DOCUMENT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DOCUMENT {
        return Err(FileError::Corrupt(format!(
            "{name} is larger than {MAX_DOCUMENT} bytes"
        )));
    }
    Ok(bytes)
}

/// Brings `document.json` of `schema` up to [`SCHEMA`], one schema at a
/// time. Each migration is a function from schema N to N + 1, listed here
/// and tested with a file of schema N in `tests/corpus/`.
pub fn migrate(value: Value, schema: u32) -> Result<Value, FileError> {
    if schema == 0 {
        return Err(FileError::Corrupt("schema 0".into()));
    }
    // Schema 1 is the first; migrations are added here as N => N + 1.
    let migrations: [fn(Value) -> Result<Value, FileError>; 0] = [];
    let mut value = value;
    for migration in migrations.iter().skip(schema as usize - 1) {
        value = migration(value)?;
    }
    Ok(value)
}

/// Opens a `.shapeit` file.
pub fn load(path: &Path) -> Result<Document, FileError> {
    from_reader(io::BufReader::new(File::open(path)?))
}

/// What was built, as stored in the file at `path`; none when the file has
/// none or cannot be read.
pub fn load_cache(path: &Path) -> Option<Vec<u8>> {
    let mut zip = ZipArchive::new(io::BufReader::new(File::open(path).ok()?)).ok()?;
    entry(&mut zip, CACHE, FileError::Corrupt).ok()
}

/// Saves atomically: writes a temporary file beside `path`, flushes it to
/// disk and renames it over `path`. An existing file is kept as
/// `<name>.bak` first. Asking before overwriting is the caller's job.
pub fn save(document: &Document, path: &Path) -> Result<(), FileError> {
    save_with(document, None, path)
}

/// [`save`] with what was built beside the steps.
pub fn save_with(document: &Document, cache: Option<&[u8]>, path: &Path) -> Result<(), FileError> {
    let bytes = to_bytes_with(document, cache)?;
    let temporary = sibling(path, &format!(".tmp-{}", std::process::id()));
    let written = (|| -> io::Result<()> {
        let mut file = File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&temporary);
        return Err(e.into());
    }
    if path.exists() {
        fs::copy(path, backup_path(path))?;
    }
    if let Err(e) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(e.into());
    }
    Ok(())
}

/// Where `save` keeps the previous version of `path`.
pub fn backup_path(path: &Path) -> PathBuf {
    sibling(path, ".bak")
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// The writing lock of an open document: a second ShapeIt that opens the
/// same file sees it locked and opens it read-only. It is an OS lock on a
/// file beside the document, so it ends with the process even if it dies.
#[derive(Debug)]
pub struct Lock {
    file: File,
    path: PathBuf,
}

impl Lock {
    /// Takes the lock of `document`, or `FileError::Locked`.
    pub fn take(document: &Path) -> Result<Self, FileError> {
        let path = lock_path(document);
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { file, path }),
            Err(fs::TryLockError::WouldBlock) => Err(FileError::Locked),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        let _ = fs::remove_file(&self.path);
    }
}

fn lock_path(document: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".~");
    name.push(document.file_name().unwrap_or_default());
    name.push(".lock");
    document.with_file_name(name)
}
