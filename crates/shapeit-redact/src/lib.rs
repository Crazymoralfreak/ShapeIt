//! Removes personal data and secrets from text before it leaves the
//! program or lands in a file someone may share: chat requests, crash
//! dumps, logs, "Report a problem" archives (MY-82 rule 26, plan §2.2).
//!
//! What is replaced:
//! - the home folder (`C:\Users\name`, `/Users/name`, `/home/name`) by `~`;
//! - the user name, wherever it stands alone, by `<user>`;
//! - known key and token shapes (OpenAI/Anthropic-style keys, GitHub and
//!   GitLab tokens, AWS access keys, JWTs, `Bearer …`, private key blocks);
//! - values of `key=…`, `token: …`, `password=…` and similar pairs;
//! - e-mail addresses and the secrets the caller names explicitly.
//!
//! The rules err on the side of replacing too much: a log line that loses a
//! harmless value is better than a leaked key. The name of this crate in
//! MY-82 is `it-redact`; it moves to the shared crate once there is one.

use std::sync::OnceLock;

use regex::Regex;

/// What a replaced key or token becomes.
pub const SECRET: &str = "<secret>";
const USER: &str = "<user>";
const EMAIL: &str = "<email>";

/// The personal data of the current user and any secrets known to the
/// caller.
#[derive(Clone, Debug, Default)]
pub struct Redactor {
    home: Option<String>,
    user: Option<String>,
    secrets: Vec<String>,
}

impl Redactor {
    /// A redactor for the user running the program.
    pub fn for_current_user() -> Self {
        let home = std::env::var("USERPROFILE")
            .ok()
            .or_else(|| std::env::var("HOME").ok());
        let user = std::env::var("USERNAME")
            .ok()
            .or_else(|| std::env::var("USER").ok());
        Self::new(home, user)
    }

    pub fn new(home: Option<String>, user: Option<String>) -> Self {
        let clean = |s: Option<String>| {
            s.map(|s| s.trim_end_matches(['/', '\\']).to_owned())
                .filter(|s| s.chars().count() >= 2)
        };
        Self {
            home: clean(home),
            user: clean(user),
            secrets: Vec::new(),
        }
    }

    /// Also replaces this exact value, e.g. the chat key read from the
    /// keyring. Values shorter than 4 characters are ignored: replacing
    /// them would mangle ordinary text.
    pub fn with_secret(mut self, secret: impl Into<String>) -> Self {
        let secret = secret.into();
        if secret.chars().count() >= 4 {
            self.secrets.push(secret);
        }
        self
    }

    /// `text` with personal data and secrets replaced.
    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for secret in &self.secrets {
            out = out.replace(secret.as_str(), SECRET);
        }
        for (re, replacement) in rules() {
            out = re.replace_all(&out, *replacement).into_owned();
        }
        if let Some(home) = &self.home {
            out = replace_path_prefix(&out, home);
        }
        if let Some(user) = &self.user
            && let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(user)))
        {
            out = re.replace_all(&out, USER).into_owned();
        }
        out
    }
}

/// Replaces `home` by `~`, with either kind of slash and any letter case
/// of a Windows drive path.
fn replace_path_prefix(text: &str, home: &str) -> String {
    let forward = home.replace('\\', "/");
    let back = home.replace('/', "\\");
    let mut out = text.to_owned();
    for variant in [home.to_owned(), forward, back] {
        let pattern = format!("(?i){}", regex::escape(&variant));
        if let Ok(re) = Regex::new(&pattern) {
            out = re.replace_all(&out, "~").into_owned();
        }
    }
    out
}

fn rules() -> &'static [(Regex, &'static str)] {
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    RULES.get_or_init(|| {
        let sources: [(&str, &str); 10] = [
            // PEM private keys, whole block.
            (
                r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
                SECRET,
            ),
            // Authorization headers.
            (r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}", "$1 <secret>"),
            // Quoted values of keys that name a secret, spaces included.
            (
                r#"(?i)\b([a-z0-9_-]*(?:api[_-]?key|apikey|secret|token|password|passwd|pwd|auth)[a-z0-9_-]*)(["']?\s*[:=]\s*)"[^"\n]*""#,
                "$1$2\"<secret>\"",
            ),
            // Unquoted values of keys that name a secret.
            (
                r#"(?i)\b([a-z0-9_-]*(?:api[_-]?key|apikey|secret|token|password|passwd|pwd|auth)[a-z0-9_-]*)(["']?\s*[:=]\s*["']?)[^\s"',;&]{4,}"#,
                "$1$2<secret>",
            ),
            // sk-..., sk-ant-..., pk-... style keys.
            (r"\b(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}", SECRET),
            // GitHub and GitLab tokens.
            (r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{16,})", SECRET),
            // AWS access key ids.
            (r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b", SECRET),
            // JWTs.
            (r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", SECRET),
            // Google API keys.
            (r"\bAIza[0-9A-Za-z_-]{35}\b", SECRET),
            // E-mail addresses.
            (r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b", EMAIL),
        ];
        sources
            .iter()
            .filter_map(|(pattern, replacement)| {
                Regex::new(pattern).ok().map(|re| (re, *replacement))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> Redactor {
        Redactor::new(Some(r"C:\Users\Dmitry".into()), Some("Dmitry".into()))
    }

    #[test]
    fn all_rules_compile() {
        assert_eq!(rules().len(), 10);
    }

    #[test]
    fn home_folder_and_user_name() {
        let r = r();
        assert_eq!(
            r.redact(r"opened C:\Users\Dmitry\Documents\bracket.shapeit"),
            r"opened ~\Documents\bracket.shapeit"
        );
        assert_eq!(r.redact("c:/users/dmitry/x.step"), "~/x.step");
        assert_eq!(r.redact("signed in as Dmitry."), "signed in as <user>.");
        // Part of another word stays.
        assert_eq!(r.redact("Dmitryenko"), "Dmitryenko");
        let unix = Redactor::new(Some("/home/ann/".into()), Some("ann".into()));
        assert_eq!(unix.redact("/home/ann/.config/x"), "~/.config/x");
    }

    #[test]
    fn keys_and_tokens() {
        let r = Redactor::default();
        for (input, expected) in [
            (
                "key sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUV end",
                "key <secret> end",
            ),
            // The header name says "auth", so its whole value goes; too much
            // rather than too little.
            (
                "Authorization: Bearer abc.DEF-123_xyz",
                "Authorization: <secret> <secret>",
            ),
            ("Bearer abc.DEF-123_xyz", "Bearer <secret>"),
            ("api_key=hunter2hunter2&x=1", "api_key=<secret>&x=1"),
            (
                "\"password\": \"correct horse\"",
                "\"password\": \"<secret>\"",
            ),
            ("ghp_0123456789abcdefghijABCDEFGHIJ", "<secret>"),
            ("AKIAABCDEFGHIJKLMNOP", "<secret>"),
            ("mail me: a.b@example.org", "mail me: <email>"),
            (
                "-----BEGIN PRIVATE KEY-----\nMIIB\n-----END PRIVATE KEY-----",
                "<secret>",
            ),
        ] {
            assert_eq!(r.redact(input), expected, "{input:?}");
        }
    }

    #[test]
    fn named_secrets() {
        let r = Redactor::default()
            .with_secret("my-local-key-42")
            .with_secret("ab");
        assert_eq!(r.redact("x my-local-key-42 y ab"), "x <secret> y ab");
    }

    #[test]
    fn ordinary_text_is_kept() {
        let r = r();
        for text in [
            "Extrude 25 mm, fillet 2,5 mm",
            "Скругление ребра R5",
            "token count: 12",
            "Thread M8x1.25",
        ] {
            assert_eq!(r.redact(text), text);
        }
    }
}
