//! The command registry of ShapeIt.
//!
//! Everything the window can do is a command with an id, a label and an
//! optional shortcut. The keyboard, menus, the command palette, the chat,
//! MCP and scripts all go through this registry, so they offer the same
//! things under the same names.
//!
//! Shortcuts are bound to physical keys, not to the characters they type:
//! Ctrl+Q is the key in the place of Q on a US keyboard, so it also works
//! with the Russian layout, where that key types Й.

use std::collections::HashMap;

use egui::{Key, Modifiers};

/// A keyboard shortcut on a physical key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    /// Ctrl on Windows and Linux, ⌘ on macOS.
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    /// The key by its position on a US keyboard.
    pub key: Key,
}

impl Shortcut {
    pub const fn key(key: Key) -> Self {
        Self {
            command: false,
            shift: false,
            alt: false,
            key,
        }
    }

    pub const fn command(key: Key) -> Self {
        Self {
            command: true,
            shift: false,
            alt: false,
            key,
        }
    }

    /// Whether `modifiers` match exactly.
    pub fn matches_modifiers(&self, modifiers: Modifiers) -> bool {
        modifiers.command == self.command
            && modifiers.shift == self.shift
            && modifiers.alt == self.alt
    }

    /// The label with the key named by `layout`: the character the key
    /// types in the current layout, once the program has seen it.
    pub fn label_in(&self, mac: bool, layout: &LayoutMap) -> String {
        let mut out = self.label(mac);
        if let Some(c) = layout.char_of(self.key) {
            let latin = self.key.symbol_or_name();
            out.truncate(out.len() - latin.len());
            out.extend(c.to_uppercase());
        }
        out
    }

    /// Text for menus and tooltips, e.g. `Ctrl+Q` or `⌘Q`.
    pub fn label(&self, mac: bool) -> String {
        let mut out = String::new();
        if mac {
            if self.alt {
                out.push('⌥');
            }
            if self.shift {
                out.push('⇧');
            }
            if self.command {
                out.push('⌘');
            }
        } else {
            for (on, name) in [
                (self.command, "Ctrl+"),
                (self.alt, "Alt+"),
                (self.shift, "Shift+"),
            ] {
                if on {
                    out.push_str(name);
                }
            }
        }
        out.push_str(self.key.symbol_or_name());
        out
    }
}

/// Which character each physical key types in the current layout, learnt
/// from typing: a key press followed in the same frame by the text it
/// produced. Nothing asks the system, so this works the same on every
/// platform; until a key has been typed its label stays Latin.
#[derive(Clone, Debug, Default)]
pub struct LayoutMap {
    chars: HashMap<Key, char>,
}

impl LayoutMap {
    pub fn char_of(&self, key: Key) -> Option<char> {
        self.chars.get(&key).copied()
    }

    /// Learns from the events of one frame. Returns whether a label changed.
    pub fn observe(&mut self, events: &[egui::Event]) -> bool {
        let mut changed = false;
        let mut pending: Option<Key> = None;
        for event in events {
            match event {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.command && !modifiers.ctrl && !modifiers.alt => {
                    pending = Some(physical_key.unwrap_or(*key));
                }
                egui::Event::Text(text) => {
                    let mut chars = text.chars();
                    if let (Some(key), Some(c), None) = (pending.take(), chars.next(), chars.next())
                        && c.is_alphanumeric()
                    {
                        // Shift may be held: keep the unshifted form.
                        let c = c.to_lowercase().next().unwrap_or(c);
                        changed |= self.chars.insert(key, c) != Some(c);
                    }
                }
                _ => pending = None,
            }
        }
        changed
    }
}

/// A command of the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: CommandId,
    /// The menu the command is in.
    pub menu: Menu,
    /// Fluent key of the label.
    pub label_key: &'static str,
    pub shortcut: Option<Shortcut>,
}

/// The menus of the menu bar, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Menu {
    File,
    Help,
}

impl Menu {
    pub const ALL: [Menu; 2] = [Menu::File, Menu::Help];

    /// Fluent key of the menu title.
    pub fn label_key(self) -> &'static str {
        match self {
            Menu::File => "menu-file",
            Menu::Help => "menu-help",
        }
    }
}

/// Ids of the commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    OpenSettings,
    Quit,
    CheckUpdates,
    About,
    Help,
    ReportProblem,
    ExportSettings,
    ImportSettings,
}

impl CommandId {
    /// The stable name used by MCP, scripts and keymap files.
    pub fn name(self) -> &'static str {
        match self {
            CommandId::OpenSettings => "app.settings",
            CommandId::Quit => "app.quit",
            CommandId::CheckUpdates => "app.check-updates",
            CommandId::About => "app.about",
            CommandId::Help => "app.help",
            CommandId::ReportProblem => "app.report-problem",
            CommandId::ExportSettings => "app.export-settings",
            CommandId::ImportSettings => "app.import-settings",
        }
    }
}

/// All commands, in menu order.
pub const COMMANDS: &[Command] = &[
    Command {
        id: CommandId::OpenSettings,
        menu: Menu::File,
        label_key: "cmd-settings",
        shortcut: Some(Shortcut::command(Key::Comma)),
    },
    Command {
        id: CommandId::ExportSettings,
        menu: Menu::File,
        label_key: "cmd-export-settings",
        shortcut: None,
    },
    Command {
        id: CommandId::ImportSettings,
        menu: Menu::File,
        label_key: "cmd-import-settings",
        shortcut: None,
    },
    Command {
        id: CommandId::Quit,
        menu: Menu::File,
        label_key: "cmd-quit",
        shortcut: Some(Shortcut::command(Key::Q)),
    },
    Command {
        id: CommandId::Help,
        menu: Menu::Help,
        label_key: "cmd-help",
        shortcut: Some(Shortcut::key(Key::F1)),
    },
    Command {
        id: CommandId::CheckUpdates,
        menu: Menu::Help,
        label_key: "cmd-check-updates",
        shortcut: None,
    },
    Command {
        id: CommandId::ReportProblem,
        menu: Menu::Help,
        label_key: "cmd-report-problem",
        shortcut: None,
    },
    Command {
        id: CommandId::About,
        menu: Menu::Help,
        label_key: "cmd-about",
        shortcut: None,
    },
];

pub fn find(id: CommandId) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// The commands whose shortcuts were pressed in this frame, by physical key.
pub fn triggered(input: &egui::InputState) -> Vec<CommandId> {
    let mut out = Vec::new();
    for event in &input.events {
        if let egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
        {
            let physical = physical_key.unwrap_or(*key);
            out.extend(
                COMMANDS
                    .iter()
                    .filter(|c| {
                        c.shortcut
                            .is_some_and(|s| s.key == physical && s.matches_modifiers(*modifiers))
                    })
                    .map(|c| c.id),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_do_not_collide() {
        let mut seen = std::collections::HashSet::new();
        for c in COMMANDS {
            if let Some(s) = c.shortcut {
                assert!(seen.insert(s), "{} reuses {:?}", c.id.name(), s);
            }
        }
    }

    #[test]
    fn names_are_unique_and_dotted() {
        let mut names: Vec<_> = COMMANDS.iter().map(|c| c.id.name()).collect();
        assert!(names.iter().all(|n| n.contains('.') && n.is_ascii()));
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    fn press(key: Key, physical: Option<Key>, modifiers: Modifiers) -> egui::InputState {
        let mut input = egui::InputState::default();
        input.events.push(egui::Event::Key {
            key,
            physical_key: physical,
            pressed: true,
            repeat: false,
            modifiers,
        });
        input
    }

    #[test]
    fn russian_layout_triggers_by_physical_key() {
        // With the Russian layout the key of Q types Й. egui-winit cannot
        // name Й, so it reports the physical key as the key too.
        let input = press(Key::Q, Some(Key::Q), Modifiers::COMMAND);
        assert_eq!(triggered(&input), vec![CommandId::Quit]);
    }

    #[test]
    fn azerty_triggers_by_position_not_by_letter() {
        // On AZERTY the key in the place of Q types A: Ctrl on that key is
        // Quit, Ctrl on the key that types Q is not.
        let input = press(Key::A, Some(Key::Q), Modifiers::COMMAND);
        assert_eq!(triggered(&input), vec![CommandId::Quit]);
        let input = press(Key::Q, Some(Key::A), Modifiers::COMMAND);
        assert!(triggered(&input).is_empty());
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let input = press(Key::Q, Some(Key::Q), Modifiers::COMMAND | Modifiers::SHIFT);
        assert!(triggered(&input).is_empty());
        let input = press(Key::Q, Some(Key::Q), Modifiers::NONE);
        assert!(triggered(&input).is_empty());
    }

    #[test]
    fn labels_follow_the_typed_layout() {
        let mut layout = LayoutMap::default();
        let s = Shortcut::command(Key::Q);
        assert_eq!(s.label_in(false, &layout), "Ctrl+Q");
        let typed = |key, physical, text: &str| {
            vec![
                egui::Event::Key {
                    key,
                    physical_key: Some(physical),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::Text(text.to_owned()),
            ]
        };
        // Russian: the key of Q types й.
        assert!(layout.observe(&typed(Key::Q, Key::Q, "й")));
        assert_eq!(s.label_in(false, &layout), "Ctrl+Й");
        assert_eq!(s.label_in(true, &layout), "⌘Й");
        assert!(!layout.observe(&typed(Key::Q, Key::Q, "Й")));
        // AZERTY: the key in the place of Q types a.
        let mut azerty = LayoutMap::default();
        azerty.observe(&typed(Key::A, Key::Q, "a"));
        assert_eq!(s.label_in(false, &azerty), "Ctrl+A");
        // Russian: the key of the comma types б, so Ctrl+, reads Ctrl+Б.
        layout.observe(&typed(Key::Comma, Key::Comma, "б"));
        assert_eq!(
            Shortcut::command(Key::Comma).label_in(false, &layout),
            "Ctrl+Б"
        );
        // Punctuation and text from an input method are not learnt.
        let mut other = LayoutMap::default();
        assert!(!other.observe(&typed(Key::Slash, Key::Slash, ".")));
        assert!(!other.observe(&typed(Key::W, Key::W, "ab")));
    }

    #[test]
    fn labels() {
        let s = Shortcut::command(Key::Q);
        assert_eq!(s.label(false), "Ctrl+Q");
        assert_eq!(s.label(true), "⌘Q");
    }
}
