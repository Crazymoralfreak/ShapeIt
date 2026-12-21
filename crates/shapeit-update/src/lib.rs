//! Updates of ShapeIt, the way PixelIt does them (MY-82 rule 2, plan §4.2).
//!
//! - The release workflow publishes `latest.json` in the format of the Tauri
//!   updater: `version`, `notes`, `pub_date` and, per platform, the address
//!   of the update file and its minisign signature.
//! - The installed copy checks it on start, at most once a day, if the user
//!   did not turn checks off. A portable copy only reports a new version.
//! - Nothing is downloaded before the user chooses "Update". The download is
//!   checked against the public key built into the program; a file with a
//!   wrong signature is never run.
//!
//! The network goes only to the addresses in `PRIVACY.md`.

use std::collections::HashMap;
use std::time::Duration;

use base64::Engine as _;
use serde::Deserialize;

/// Where the manifest of the latest release is.
pub const MANIFEST_URL: &str =
    "https://github.com/Crazymoralfreak/ShapeIt/releases/latest/download/latest.json";

/// The public key that update files must be signed with: the base64 of a
/// minisign public key file, as the Tauri updater writes it.
pub const PUBLIC_KEY: &str = include_str!("../updater.pub");

/// A day, in seconds: the shortest time between two automatic checks.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

const MANIFEST_LIMIT: u64 = 1024 * 1024;
const DOWNLOAD_LIMIT: u64 = 2 * 1024 * 1024 * 1024;

/// `latest.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub platforms: HashMap<String, PlatformFile>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlatformFile {
    pub url: String,
    pub signature: String,
}

/// A newer version the user can be offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub signature: String,
}

#[derive(Debug)]
pub enum UpdateError {
    Network(String),
    BadManifest(String),
    BadVersion(String),
    /// The signature is missing, malformed, or does not match the file.
    BadSignature,
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdateError::Network(e) => write!(f, "network error: {e}"),
            UpdateError::BadManifest(e) => write!(f, "the release description is invalid: {e}"),
            UpdateError::BadVersion(v) => write!(f, "invalid version {v:?}"),
            UpdateError::BadSignature => f.write_str("the signature of the update does not match"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl UpdateError {
    /// Fluent keys of the message and of the next step.
    pub fn message_keys(&self) -> (&'static str, &'static str) {
        match self {
            UpdateError::Network(_) => ("update-error-network", "update-error-network-next"),
            UpdateError::BadManifest(_) | UpdateError::BadVersion(_) => {
                ("update-error-manifest", "update-error-manifest-next")
            }
            UpdateError::BadSignature => ("update-error-signature", "update-error-signature-next"),
        }
    }
}

/// The key of this build in `platforms` of `latest.json`.
pub fn platform_id() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "aarch64") => "windows-aarch64",
        ("windows", _) => "windows-x86_64",
        ("macos", "aarch64") => "darwin-aarch64",
        ("macos", _) => "darwin-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        _ => "linux-x86_64",
    }
}

/// Whether an automatic check is due.
pub fn check_due(enabled: bool, last_check: Option<u64>, now: u64) -> bool {
    enabled && last_check.is_none_or(|t| now.saturating_sub(t) >= CHECK_INTERVAL_SECS || t > now)
}

pub fn parse_manifest(text: &str) -> Result<Manifest, UpdateError> {
    serde_json::from_str(text).map_err(|e| UpdateError::BadManifest(e.to_string()))
}

/// The offer for this platform if `manifest` has a version newer than
/// `current` that the user did not skip.
pub fn offer(
    manifest: &Manifest,
    current: &str,
    skipped: Option<&str>,
    platform: &str,
) -> Result<Option<Offer>, UpdateError> {
    let parse = |v: &str| {
        semver::Version::parse(v.trim_start_matches('v'))
            .map_err(|_| UpdateError::BadVersion(v.to_owned()))
    };
    let latest = parse(&manifest.version)?;
    if latest <= parse(current)? {
        return Ok(None);
    }
    if skipped.is_some_and(|s| parse(s).is_ok_and(|s| s == latest)) {
        return Ok(None);
    }
    let Some(file) = manifest.platforms.get(platform) else {
        return Ok(None);
    };
    Ok(Some(Offer {
        version: latest.to_string(),
        notes: manifest.notes.clone().unwrap_or_default(),
        url: file.url.clone(),
        signature: file.signature.clone(),
    }))
}

/// Checks `data` against `signature` and `public_key`, both in the base64
/// form of `latest.json` (base64 of the minisign text files).
pub fn verify(public_key: &str, data: &[u8], signature: &str) -> Result<(), UpdateError> {
    let decode = |s: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or(UpdateError::BadSignature)
    };
    let key = minisign_verify::PublicKey::decode(&decode(public_key)?)
        .map_err(|_| UpdateError::BadSignature)?;
    let sig = minisign_verify::Signature::decode(&decode(signature)?)
        .map_err(|_| UpdateError::BadSignature)?;
    key.verify(data, &sig, false)
        .map_err(|_| UpdateError::BadSignature)
}

/// Fetching over HTTPS; a trait so tests run without a network.
pub trait Fetch {
    fn fetch(&self, url: &str, limit: u64) -> Result<Vec<u8>, UpdateError>;
}

/// The real network, with timeouts.
pub struct HttpFetch {
    agent: ureq::Agent,
}

impl Default for HttpFetch {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(600)))
            .user_agent(concat!("ShapeIt/", env!("CARGO_PKG_VERSION")))
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl Fetch for HttpFetch {
    fn fetch(&self, url: &str, limit: u64) -> Result<Vec<u8>, UpdateError> {
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|e| UpdateError::Network(e.to_string()))
    }
}

/// Reads the manifest at `url` and returns the offer for this build.
pub fn check(
    fetch: &dyn Fetch,
    url: &str,
    current: &str,
    skipped: Option<&str>,
) -> Result<Option<Offer>, UpdateError> {
    let bytes = fetch.fetch(url, MANIFEST_LIMIT)?;
    let text = String::from_utf8(bytes).map_err(|e| UpdateError::BadManifest(e.to_string()))?;
    offer(&parse_manifest(&text)?, current, skipped, platform_id())
}

/// Downloads the update file of `offer` and returns it only if its
/// signature matches `public_key`.
pub fn download(
    fetch: &dyn Fetch,
    offer: &Offer,
    public_key: &str,
) -> Result<Vec<u8>, UpdateError> {
    let data = fetch.fetch(&offer.url, DOWNLOAD_LIMIT)?;
    verify(public_key, &data, &offer.signature)?;
    Ok(data)
}

pub mod install;

#[cfg(test)]
mod tests;
