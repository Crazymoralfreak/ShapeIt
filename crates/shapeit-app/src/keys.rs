//! The sheet of keys ("?"), where they are also changed.

use eframe::egui;
use shapeit_commands::{COMMANDS, CommandId, Menu, Shortcut};

use crate::ShapeItApp;

impl ShapeItApp {
    /// The keys of a command: the user's own, or the preset's.
    pub(crate) fn shortcut(&self, id: CommandId) -> Option<Shortcut> {
        match self.settings.keys.get(id.name()) {
            Some(text) => Shortcut::from_text(text),
            None => self.preset().shortcut(id),
        }
    }

    /// Gives `keys` to `id`; whatever had them before is left without.
    pub(crate) fn assign_keys(&mut self, id: CommandId, keys: Shortcut) {
        let holders: Vec<CommandId> = COMMANDS
            .iter()
            .map(|c| c.id)
            .filter(|&c| {
                c != id
                    && c.for_whole_bodies() == id.for_whole_bodies()
                    && self.shortcut(c) == Some(keys)
            })
            .collect();
        for other in holders {
            self.settings
                .keys
                .insert(other.name().to_owned(), String::new());
        }
        self.settings
            .keys
            .insert(id.name().to_owned(), keys.to_text());
        self.save_settings();
    }

    /// The next key pressed goes to the command waiting for one.
    pub(crate) fn capture_keys(&mut self, ctx: &egui::Context) {
        let Some(id) = self.capturing else {
            return;
        };
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((physical_key.unwrap_or(*key), *modifiers)),
                _ => None,
            })
        });
        let Some((key, modifiers)) = pressed else {
            return;
        };
        self.capturing = None;
        if key != egui::Key::Escape {
            self.assign_keys(
                id,
                Shortcut {
                    command: modifiers.command,
                    shift: modifiers.shift,
                    alt: modifiers.alt,
                    key,
                },
            );
        }
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { .. })));
    }

    pub(crate) fn shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.shortcuts_open {
            return;
        }
        let mac = cfg!(target_os = "macos");
        let mut open = true;
        let mut reset = false;
        let mut change = None;
        crate::modal::window(ctx, self.tr.tr("shortcuts-title"), &mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label(self.tr.tr("shortcuts-hint"));
                if !self.settings.keys.is_empty()
                    && ui.button(self.tr.tr("shortcuts-reset")).clicked()
                {
                    reset = true;
                }
                for menu in Menu::ALL {
                    ui.add_space(8.0);
                    ui.strong(self.tr.tr(menu.label_key()));
                    egui::Grid::new(("shortcuts", menu.label_key()))
                        .num_columns(2)
                        .min_col_width(250.0)
                        .striped(true)
                        .show(ui, |ui| {
                            for command in COMMANDS.iter().filter(|c| c.menu == menu) {
                                let name = self.tr.tr(command.label_key);
                                ui.label(&name);
                                let keys = if self.capturing == Some(command.id) {
                                    self.tr.tr("shortcuts-press")
                                } else {
                                    self.shortcut(command.id).map_or_else(
                                        || "—".to_owned(),
                                        |s| s.label_in(mac, &self.layout),
                                    )
                                };
                                let response = ui.button(keys);
                                let label =
                                    self.tr.tr_args("shortcuts-of", &[("name", name.as_str())]);
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        label.clone(),
                                    )
                                });
                                if response.clicked() {
                                    change = Some(command.id);
                                }
                                ui.end_row();
                            }
                        });
                }
            });
        if reset {
            self.settings.keys.clear();
            self.save_settings();
        }
        if change.is_some() {
            self.capturing = change;
        }
        if !open && self.capturing.is_none() {
            self.shortcuts_open = false;
        }
    }
}

/// The keys held when the mouse button of this frame was let go or
/// pressed. The state at the end of the frame has already lost a key that
/// was released right after the click.
pub(crate) fn clicked_with(ui: &egui::Ui) -> egui::Modifiers {
    ui.input(|i| {
        i.events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::PointerButton { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or(i.modifiers)
    })
}
