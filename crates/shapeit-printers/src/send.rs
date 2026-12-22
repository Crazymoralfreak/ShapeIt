//! The HTTP APIs of the printer hosts.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shapeit_redact::Redactor;

use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    OctoPrint,
    Moonraker,
    PrusaLink,
}

/// A printer as the settings keep it; the key is not part of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Printer {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// `http://host[:port]`.
    pub address: String,
}

/// What a printer says it is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// The host's own word: "Printing", "standby", "IDLE".
    pub state: String,
    /// 0..1, when the host says.
    pub progress: Option<f64>,
    pub file: Option<String>,
}

const REPLY_LIMIT: u64 = 1 << 20;

/// The address without a trailing slash, if it is a plain web address with
/// no user, path or query.
fn base(address: &str) -> Result<String, Error> {
    let trimmed = address.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .ok_or(Error::Address)?;
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return Err(Error::Address);
    }
    Ok(trimmed.to_owned())
}

/// A G-code file name safe in a header and a URL.
fn file_name(name: &str) -> Result<String, Error> {
    let stem = name.strip_suffix(".gcode").unwrap_or(name);
    let clean: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = clean.trim_matches('.');
    if clean.is_empty() || clean.len() > 120 {
        return Err(Error::Name);
    }
    Ok(format!("{clean}.gcode"))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .user_agent("ShapeIt")
        .build()
        .into()
}

/// A host's words or a network error with personal data and the key taken
/// out: they may end in a report.
fn clean(text: &str, key: Option<&str>) -> String {
    let redactor = Redactor::for_current_user();
    match key {
        Some(key) => redactor.with_secret(key).redact(text),
        None => redactor.redact(text),
    }
}

fn read(
    mut response: ureq::http::Response<ureq::Body>,
    key: Option<&str>,
) -> Result<String, Error> {
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(REPLY_LIMIT)
        .read_to_string()
        .map_err(|e| Error::Network(e.to_string()))?;
    if !(200..300).contains(&status) {
        let message: String = text.chars().take(200).collect();
        return Err(Error::Refused(status, clean(&message, key)));
    }
    Ok(text)
}

fn network(e: ureq::Error, key: Option<&str>) -> Error {
    Error::Network(clean(&e.to_string(), key))
}

/// A multipart body with the file and the fields; returns it with its
/// boundary.
fn multipart(name: &str, data: &[u8], fields: &[(&str, &str)]) -> Result<(Vec<u8>, String), Error> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| Error::Network(e.to_string()))?;
    let boundary = format!(
        "shapeit{}",
        random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let mut body = Vec::with_capacity(data.len() + 512);
    for (key, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Ok((body, boundary))
}

/// Uploads `gcode` as `name`; with `start`, prints it at once. Returns the
/// name it was stored under.
pub fn send(
    printer: &Printer,
    key: Option<&str>,
    name: &str,
    gcode: &[u8],
    start: bool,
) -> Result<String, Error> {
    let base = base(&printer.address)?;
    let name = file_name(name)?;
    let agent = agent();
    let text = match printer.kind {
        Kind::OctoPrint | Kind::Moonraker => {
            let url = match printer.kind {
                Kind::OctoPrint => format!("{base}/api/files/local"),
                _ => format!("{base}/server/files/upload"),
            };
            let flag = if start { "true" } else { "false" };
            let fields: &[(&str, &str)] = match printer.kind {
                Kind::OctoPrint => &[("select", flag), ("print", flag)],
                _ => &[("print", flag)],
            };
            let (body, boundary) = multipart(&name, gcode, fields)?;
            let mut request = agent.post(&url).header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            );
            if let Some(key) = key {
                request = request.header("X-Api-Key", key);
            }
            read(request.send(&body[..]).map_err(|e| network(e, key))?, key)?
        }
        Kind::PrusaLink => {
            let mut request = agent
                .put(format!("{base}/api/v1/files/usb/{name}"))
                .header("Content-Type", "text/x.gcode")
                .header("Overwrite", "?1")
                .header("Print-After-Upload", if start { "?1" } else { "?0" });
            if let Some(key) = key {
                request = request.header("X-Api-Key", key);
            }
            read(request.send(gcode).map_err(|e| network(e, key))?, key)?
        }
    };
    let _ = text;
    Ok(name)
}

fn get(printer: &Printer, key: Option<&str>, path: &str) -> Result<Value, Error> {
    let url = format!("{}{path}", base(&printer.address)?);
    let mut request = agent().get(url);
    if let Some(key) = key {
        request = request.header("X-Api-Key", key);
    }
    let text = read(request.call().map_err(|e| network(e, key))?, key)?;
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&text).map_err(|e| Error::Answer(e.to_string()))
}

/// What the printer is doing now.
pub fn status(printer: &Printer, key: Option<&str>) -> Result<Status, Error> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let missing = || Error::Answer("no state in the answer".into());
    Ok(match printer.kind {
        Kind::OctoPrint => {
            let v = get(printer, key, "/api/job")?;
            Status {
                state: text(&v["state"]).ok_or_else(missing)?,
                progress: v["progress"]["completion"].as_f64().map(|p| p / 100.0),
                file: text(&v["job"]["file"]["name"]),
            }
        }
        Kind::Moonraker => {
            let v = get(
                printer,
                key,
                "/printer/objects/query?print_stats&virtual_sdcard",
            )?;
            let s = &v["result"]["status"];
            Status {
                state: text(&s["print_stats"]["state"]).ok_or_else(missing)?,
                progress: s["virtual_sdcard"]["progress"].as_f64(),
                file: text(&s["print_stats"]["filename"]).filter(|f| !f.is_empty()),
            }
        }
        Kind::PrusaLink => {
            let v = get(printer, key, "/api/v1/status")?;
            Status {
                state: text(&v["printer"]["state"]).ok_or_else(missing)?,
                progress: v["job"]["progress"].as_f64().map(|p| p / 100.0),
                file: None,
            }
        }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    /// A one-request printer: answers `reply` and gives back the request.
    fn emulator(status: &str, reply: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let status = status.to_owned();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut data = Vec::new();
            let mut buffer = [0u8; 4096];
            let (head_end, length) = loop {
                let n = stream.read(&mut buffer).unwrap();
                data.extend_from_slice(&buffer[..n]);
                if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&data[..at]).to_lowercase();
                    let length = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map_or(0, |v| v.trim().parse().unwrap());
                    break (at + 4, length);
                }
            };
            while data.len() < head_end + length {
                let n = stream.read(&mut buffer).unwrap();
                data.extend_from_slice(&buffer[..n]);
            }
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            String::from_utf8_lossy(&data).into_owned()
        });
        (address, handle)
    }

    fn printer(kind: Kind, address: String) -> Printer {
        Printer {
            id: "p".into(),
            name: "p".into(),
            kind,
            address,
        }
    }

    #[test]
    fn octoprint_and_moonraker_get_a_multipart_upload() {
        for (kind, path) in [
            (Kind::OctoPrint, "POST /api/files/local "),
            (Kind::Moonraker, "POST /server/files/upload "),
        ] {
            let (address, server) = emulator("201 Created", "{}");
            let name = send(
                &printer(kind, address),
                Some("k-123"),
                "Крышка v2",
                b"G28\n",
                true,
            )
            .unwrap();
            assert_eq!(name, "______ v2.gcode".replace(' ', "_"));
            let request = server.join().unwrap();
            assert!(request.starts_with(path), "{request}");
            assert!(request.to_lowercase().contains("x-api-key: k-123"));
            assert!(request.contains("name=\"print\"\r\n\r\ntrue"));
            assert!(request.contains("G28\n"));
        }
    }

    #[test]
    fn prusalink_gets_a_put_that_can_wait() {
        let (address, server) = emulator("201 Created", "");
        send(
            &printer(Kind::PrusaLink, address),
            None,
            "part.gcode",
            b"G1",
            false,
        )
        .unwrap();
        let request = server.join().unwrap();
        assert!(
            request.starts_with("PUT /api/v1/files/usb/part.gcode "),
            "{request}"
        );
        assert!(request.to_lowercase().contains("print-after-upload: ?0"));
    }

    #[test]
    fn status_is_read_from_each_host() {
        let cases = [
            (
                Kind::OctoPrint,
                r#"{"state":"Printing","progress":{"completion":42.0},"job":{"file":{"name":"a.gcode"}}}"#,
                "Printing",
            ),
            (
                Kind::Moonraker,
                r#"{"result":{"status":{"print_stats":{"state":"printing","filename":"a.gcode"},"virtual_sdcard":{"progress":0.42}}}}"#,
                "printing",
            ),
            (
                Kind::PrusaLink,
                r#"{"printer":{"state":"PRINTING"},"job":{"progress":42}}"#,
                "PRINTING",
            ),
        ];
        for (kind, reply, state) in cases {
            let (address, server) = emulator("200 OK", reply);
            let s = status(&printer(kind, address), None).unwrap();
            assert_eq!(s.state, state);
            assert!((s.progress.unwrap() - 0.42).abs() < 1e-9, "{kind:?}");
            server.join().unwrap();
        }
    }

    #[test]
    fn refusals_and_bad_addresses() {
        let (address, server) = emulator("403 Forbidden", "bad key");
        let e = send(&printer(Kind::OctoPrint, address), None, "a", b"G", false);
        assert_eq!(e, Err(Error::Refused(403, "bad key".into())));
        server.join().unwrap();
        for bad in [
            "192.168.1.2",
            "ftp://x",
            "http://u:p@host",
            "http://host/path",
            "",
        ] {
            assert_eq!(base(bad), Err(Error::Address), "{bad}");
        }
        assert_eq!(file_name("..."), Err(Error::Name));
    }
}
