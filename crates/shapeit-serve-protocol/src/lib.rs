//! The protocol between `shapeit serve` and the browser page, apart from
//! the window: what the browser sends and how it becomes egui input, and
//! what a request must carry to be let in. Small and without graphics, so
//! it can be fuzzed.

use std::collections::{HashMap, VecDeque};

use egui::Rect;
use serde::Deserialize;

/// The size the browser shows the window at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
    pub pixels_per_point: f32,
}

impl Default for Size {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 800.0,
            pixels_per_point: 1.0,
        }
    }
}

impl Size {
    pub fn pixels(&self) -> [u32; 2] {
        [
            ((self.width * self.pixels_per_point).round() as u32).clamp(1, 8192),
            ((self.height * self.pixels_per_point).round() as u32).clamp(1, 8192),
        ]
    }
}

/// A message from the browser.
#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum ClientMessage {
    Size {
        w: f32,
        h: f32,
        dpr: f32,
    },
    Move {
        x: f32,
        y: f32,
    },
    Button {
        x: f32,
        y: f32,
        b: u8,
        down: bool,
        #[serde(default)]
        m: Mods,
    },
    Wheel {
        dx: f32,
        dy: f32,
        #[serde(default)]
        m: Mods,
    },
    Key {
        key: String,
        code: String,
        down: bool,
        #[serde(default)]
        repeat: bool,
        #[serde(default)]
        m: Mods,
    },
    Text {
        s: String,
    },
    Paste {
        s: String,
    },
    /// A mirror text field got a new value.
    Set {
        id: String,
        s: String,
    },
    Leave,
    Blur,
}

#[derive(Deserialize, Debug, Default, PartialEq, Clone, Copy)]
pub struct Mods {
    #[serde(default)]
    a: bool,
    #[serde(default)]
    c: bool,
    #[serde(default)]
    s: bool,
    #[serde(default)]
    m: bool,
}

impl Mods {
    pub fn egui(self) -> egui::Modifiers {
        egui::Modifiers {
            alt: self.a,
            ctrl: self.c,
            shift: self.s,
            mac_cmd: self.m,
            command: self.c || self.m,
        }
    }
}

/// Input from the browser, as egui events for the coming frames.
#[derive(Default)]
pub struct Inputs {
    pub size: Size,
    /// Events for the coming frames, one batch a frame.
    pending: VecDeque<Vec<egui::Event>>,
    pub modifiers: egui::Modifiers,
    /// Where the mirror's nodes are, for text set through the mirror.
    bounds: HashMap<String, Rect>,
}

impl Inputs {
    /// Takes a message as the browser sent it; one that is not ours is
    /// ignored. `true` if the browser changed its size.
    pub fn text(&mut self, text: &str) -> bool {
        serde_json::from_str::<ClientMessage>(text).is_ok_and(|m| self.message(m))
    }

    /// Takes one message; `true` if the browser changed its size.
    pub fn message(&mut self, message: ClientMessage) -> bool {
        let mut resized = false;
        let mut events = Vec::new();
        match message {
            ClientMessage::Size { w, h, dpr } => {
                let size = Size {
                    width: w.clamp(64.0, 4096.0),
                    height: h.clamp(64.0, 4096.0),
                    pixels_per_point: dpr.clamp(0.5, 4.0),
                };
                resized = size != self.size;
                self.size = size;
            }
            ClientMessage::Move { x, y } => {
                events.push(egui::Event::PointerMoved(egui::pos2(x, y)))
            }
            ClientMessage::Button { x, y, b, down, m } => {
                self.set_modifiers(m.egui(), &mut events);
                let button = match b {
                    1 => egui::PointerButton::Middle,
                    2 => egui::PointerButton::Secondary,
                    3 => egui::PointerButton::Extra1,
                    4 => egui::PointerButton::Extra2,
                    _ => egui::PointerButton::Primary,
                };
                let pos = egui::pos2(x, y);
                events.push(egui::Event::PointerMoved(pos));
                events.push(egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: down,
                    modifiers: self.modifiers,
                });
            }
            ClientMessage::Wheel { dx, dy, m } => {
                self.set_modifiers(m.egui(), &mut events);
                events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(dx, dy),
                    modifiers: self.modifiers,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                });
            }
            ClientMessage::Key {
                key,
                code,
                down,
                repeat,
                m,
            } => {
                self.set_modifiers(m.egui(), &mut events);
                let physical = egui::Key::from_name(&code);
                let logical = logical_key(&key).or(physical);
                if let Some(logical) = logical {
                    if down && self.modifiers.command && !self.modifiers.shift {
                        match physical.unwrap_or(logical) {
                            egui::Key::C => events.push(egui::Event::Copy),
                            egui::Key::X => events.push(egui::Event::Cut),
                            _ => {}
                        }
                    }
                    events.push(egui::Event::Key {
                        key: logical,
                        physical_key: physical,
                        pressed: down,
                        repeat,
                        modifiers: self.modifiers,
                    });
                }
            }
            ClientMessage::Text { s } => {
                if !s.chars().any(char::is_control) {
                    events.push(egui::Event::Text(s));
                }
            }
            ClientMessage::Paste { s } => events.push(egui::Event::Paste(s)),
            ClientMessage::Set { id, s } => {
                // Click into the field, select all, then type the value:
                // what a person would do, one frame a step.
                if let Some(rect) = self.bounds.get(&id).copied() {
                    let pos = rect.center();
                    for pressed in [true, false] {
                        self.pending.push_back(vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]);
                    }
                    let all = egui::Modifiers::COMMAND;
                    self.pending.push_back(vec![egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: Some(egui::Key::A),
                        pressed: true,
                        repeat: false,
                        modifiers: all,
                    }]);
                    let mut typing = vec![egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: Some(egui::Key::A),
                        pressed: false,
                        repeat: false,
                        modifiers: all,
                    }];
                    if s.is_empty() {
                        typing.push(egui::Event::Key {
                            key: egui::Key::Delete,
                            physical_key: Some(egui::Key::Delete),
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                    } else {
                        typing.push(egui::Event::Text(s));
                    }
                    self.pending.push_back(typing);
                }
            }
            ClientMessage::Leave => events.push(egui::Event::PointerGone),
            ClientMessage::Blur => {
                self.modifiers = egui::Modifiers::NONE;
                events.push(egui::Event::WindowFocused(false));
            }
        }
        if !events.is_empty() {
            self.pending.push_back(events);
        }
        resized
    }

    fn set_modifiers(&mut self, modifiers: egui::Modifiers, events: &mut Vec<egui::Event>) {
        if modifiers != self.modifiers {
            self.modifiers = modifiers;
            events.push(egui::Event::ModifiersChanged(modifiers));
        }
    }

    /// The events of the next frame.
    pub fn next_frame(&mut self) -> Vec<egui::Event> {
        self.pending.pop_front().unwrap_or_default()
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Where the mirror's nodes are now.
    pub fn set_bounds(&mut self, bounds: HashMap<String, Rect>) {
        self.bounds = bounds;
    }
}

/// The key a browser's `KeyboardEvent.key` names.
pub fn logical_key(key: &str) -> Option<egui::Key> {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => egui::Key::from_name(&c.to_uppercase().to_string()).or(match c {
            ' ' => Some(egui::Key::Space),
            _ => None,
        }),
        _ => egui::Key::from_name(key),
    }
}

/// What a request must carry to be let in.
#[derive(Clone)]
pub struct Guard {
    pub port: u16,
    pub secret: String,
}

impl Guard {
    /// The `Host` names this server answers to: its own, nothing else.
    pub fn host_ok(&self, host: Option<&str>) -> bool {
        host.is_some_and(|h| {
            h == format!("127.0.0.1:{}", self.port) || h == format!("localhost:{}", self.port)
        })
    }

    /// A browser sends `Origin`; it must be this server's own page.
    pub fn origin_ok(&self, origin: Option<&str>) -> bool {
        origin.is_none_or(|o| {
            o == format!("http://127.0.0.1:{}", self.port)
                || o == format!("http://localhost:{}", self.port)
        })
    }

    pub fn secret_ok(&self, query: Option<&str>) -> bool {
        let given = query
            .unwrap_or_default()
            .split('&')
            .find_map(|pair| pair.strip_prefix("s="))
            .unwrap_or_default();
        same_secret(given.as_bytes(), self.secret.as_bytes())
    }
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

/// A header of an HTTP request head, by its name in any case.
pub fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// The path and query of a `GET` request head; `None` for anything else.
pub fn get_target(head: &str) -> Option<(&str, Option<&str>)> {
    let line = head.lines().next()?;
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        return None;
    }
    let target = parts.next()?;
    Some(
        target
            .split_once('?')
            .map_or((target, None), |(p, q)| (p, Some(q))),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn browser_keys_become_egui_keys() {
        assert_eq!(logical_key("a"), Some(egui::Key::A));
        assert_eq!(logical_key("Enter"), Some(egui::Key::Enter));
        assert_eq!(logical_key(" "), Some(egui::Key::Space));
        assert_eq!(logical_key(","), Some(egui::Key::Comma));
        assert_eq!(egui::Key::from_name("KeyS"), Some(egui::Key::S));
        assert_eq!(egui::Key::from_name("Comma"), Some(egui::Key::Comma));
        assert_eq!(egui::Key::from_name("Digit1"), Some(egui::Key::Num1));
    }

    #[test]
    fn messages_are_read_and_unknown_ones_refused() {
        let m: ClientMessage =
            serde_json::from_str(r#"{"t":"button","x":1,"y":2,"b":0,"down":true}"#).unwrap();
        assert_eq!(
            m,
            ClientMessage::Button {
                x: 1.0,
                y: 2.0,
                b: 0,
                down: true,
                m: Mods::default()
            }
        );
        assert!(serde_json::from_str::<ClientMessage>(r#"{"t":"rm","path":"/"}"#).is_err());
    }

    #[test]
    fn only_this_server_with_its_secret_gets_in() {
        let guard = Guard {
            port: 4000,
            secret: "abc".into(),
        };
        assert!(guard.host_ok(Some("127.0.0.1:4000")));
        assert!(guard.host_ok(Some("localhost:4000")));
        assert!(!guard.host_ok(Some("evil.example:4000")));
        assert!(!guard.host_ok(None));
        assert!(guard.origin_ok(None));
        assert!(guard.origin_ok(Some("http://localhost:4000")));
        assert!(!guard.origin_ok(Some("http://evil.example")));
        assert!(guard.secret_ok(Some("x=1&s=abc")));
        assert!(!guard.secret_ok(Some("s=abd")));
        assert!(!guard.secret_ok(None));
    }
}
