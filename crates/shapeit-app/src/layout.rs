//! The panels round the 3D view. Each can be taken by its title to another
//! side of the window, folded to a strip or put back; where they are is
//! kept in the settings.

use crate::icons::{self, Icon};
use eframe::egui;
use shapeit_commands::CommandId;
use shapeit_settings::PanelPlace;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// How wide a folded panel is.
const FOLDED: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelId {
    Tools,
    Objects,
    Chat,
    Properties,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == text)
    }

    pub fn upright(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }

    fn label_key(self) -> &'static str {
        match self {
            Side::Left => "panel-to-left",
            Side::Right => "panel-to-right",
            Side::Top => "panel-to-top",
            Side::Bottom => "panel-to-bottom",
        }
    }

    /// The side of `area` nearest `at`.
    pub fn nearest(area: egui::Rect, at: egui::Pos2) -> Self {
        let x = ((at.x - area.left()) / area.width().max(1.0)).clamp(0.0, 1.0);
        let y = ((at.y - area.top()) / area.height().max(1.0)).clamp(0.0, 1.0);
        [
            (x, Side::Left),
            (1.0 - x, Side::Right),
            (y, Side::Top),
            (1.0 - y, Side::Bottom),
        ]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(Side::Left, |(_, side)| side)
    }
}

impl PanelId {
    pub fn name(self) -> &'static str {
        match self {
            PanelId::Tools => "tools",
            PanelId::Objects => "objects",
            PanelId::Chat => "chat",
            PanelId::Properties => "properties",
            PanelId::History => "history",
        }
    }

    pub fn title_key(self) -> &'static str {
        match self {
            PanelId::Tools => "panel-tools",
            PanelId::Objects => "panel-objects",
            PanelId::Chat => "panel-chat",
            PanelId::Properties => "panel-properties",
            PanelId::History => "panel-history",
        }
    }

    pub fn home(self) -> Side {
        match self {
            PanelId::Tools | PanelId::Objects => Side::Left,
            PanelId::Chat | PanelId::Properties => Side::Right,
            PanelId::History => Side::Bottom,
        }
    }

    /// The history is a row, so it lies only along the top or the bottom.
    pub fn takes(self, side: Side) -> bool {
        self != PanelId::History || !side.upright()
    }
}

impl ShapeItApp {
    /// Where a panel is and whether it is folded.
    pub(crate) fn panel_place(&self, panel: PanelId) -> (Side, bool) {
        let kept = self.settings.layout.get(panel.name());
        let side = kept
            .and_then(|p| Side::parse(&p.side))
            .filter(|s| panel.takes(*s))
            .unwrap_or(panel.home());
        (side, kept.is_some_and(|p| p.folded))
    }

    pub(crate) fn put_panel(&mut self, panel: PanelId, side: Side, folded: bool) {
        if !panel.takes(side) {
            return;
        }
        let width = self.panel_width(panel);
        self.settings.layout.insert(
            panel.name().to_owned(),
            PanelPlace {
                side: side.name().to_owned(),
                folded,
                width,
            },
        );
        self.save_settings();
    }

    fn panel_width(&self, panel: PanelId) -> Option<u16> {
        self.settings.layout.get(panel.name()).and_then(|p| p.width)
    }

    /// Keeps the width a panel was pulled to, once the mouse lets go.
    fn keep_width(&mut self, ctx: &egui::Context, panel: PanelId, side: Side, width: f32) {
        if !side.upright() || panel == PanelId::Tools || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width = width.round().clamp(0.0, f32::from(u16::MAX)) as u16;
        let place = self
            .settings
            .layout
            .entry(panel.name().to_owned())
            .or_insert_with(|| PanelPlace {
                side: side.name().to_owned(),
                folded: false,
                width: None,
            });
        if place.width != Some(width) {
            // The first width seen is the usual one: nothing to write down.
            let pulled = place.width.is_some();
            place.width = Some(width);
            if pulled {
                self.save_settings();
            }
        }
    }

    pub(crate) fn reset_layout(&mut self) {
        self.settings.layout.clear();
        self.layout_epoch = self.layout_epoch.wrapping_add(1);
        self.settings.toolbar = true;
        self.settings.timeline = true;
        self.save_settings();
    }

    /// One panel on its side of the window.
    pub(crate) fn dock(&mut self, root: &mut egui::Ui, palette: &Palette, panel: PanelId) {
        let (side, folded) = self.panel_place(panel);
        let id = egui::Id::unique(("dock", panel.name(), side.name(), self.layout_epoch));
        let base = match side {
            Side::Left => egui::Panel::left(id),
            Side::Right => egui::Panel::right(id),
            Side::Top => egui::Panel::top(id),
            Side::Bottom => egui::Panel::bottom(id),
        };
        let frame = egui::Frame::new()
            .fill(palette.surface)
            .inner_margin(egui::Margin::symmetric(8, 5));
        let title = self.tr.tr(panel.title_key());
        if folded {
            let open = base
                .frame(frame.inner_margin(egui::Margin::same(3)))
                .resizable(false)
                .exact_size(FOLDED)
                .show(root, |ui| {
                    let name = self.tr.tr_args("panel-unfold", &[("name", &title)]);
                    let sign = match side {
                        Side::Left => "»",
                        Side::Right => "«",
                        // A folded row has room for its name.
                        Side::Top | Side::Bottom => title.as_str(),
                    };
                    let button = ui.button(sign).on_hover_text(&name);
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
                    });
                    button.clicked()
                })
                .inner;
            if open {
                self.put_panel(panel, side, false);
            }
            return;
        }
        let base = base.frame(frame);
        // A side panel is as wide as it was last pulled, and leaves the
        // view at least half of the window.
        let widest = (root.available_width() * 0.5).max(240.0);
        let wide = |usual: f32| self.panel_width(panel).map_or(usual, f32::from);
        let base = match panel {
            PanelId::Tools if side.upright() => {
                base.resizable(false)
                    .exact_size(if self.settings.rail_labels {
                        74.0
                    } else {
                        42.0
                    })
            }
            PanelId::Tools | PanelId::History => base.resizable(false),
            _ if !side.upright() => base.resizable(true),
            PanelId::Objects => base
                .resizable(true)
                .default_size(wide(270.0))
                .size_range(220.0..=widest),
            PanelId::Properties => base
                .resizable(true)
                .default_size(wide(270.0))
                .size_range(230.0..=widest),
            PanelId::Chat => base
                .resizable(true)
                .default_size(wide(320.0))
                .size_range(240.0..=widest),
        };
        let shown = base.show(root, |ui| {
            // Rows lie beside their title, columns under it.
            if side.upright() {
                self.panel_header(ui, panel, side, &title);
                self.panel_body(ui, palette, panel, side);
            } else {
                ui.horizontal(|ui| {
                    self.panel_header(ui, panel, side, "");
                    ui.vertical(|ui| self.panel_body(ui, palette, panel, side));
                });
            }
        });
        let width = shown.response.rect.width();
        self.keep_width(root.ctx(), panel, side, width);
    }

    /// The title a panel is taken by, and the fold button.
    fn panel_header(&mut self, ui: &mut egui::Ui, panel: PanelId, side: Side, title: &str) {
        let full = self.tr.tr(panel.title_key());
        let narrow = panel == PanelId::Tools || title.is_empty();
        let mut go = None;
        // Beside a row, the grip and the button stand one on another so as
        // to take no width from it.
        let row = !side.upright();
        let along = if row {
            egui::Layout::top_down(egui::Align::Center)
        } else {
            egui::Layout::left_to_right(egui::Align::Center)
        };
        let size = egui::vec2(
            if row { 18.0 } else { ui.available_width() },
            if row { 40.0 } else { 20.0 },
        );
        ui.allocate_ui_with_layout(size, along, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let grip = if narrow {
                let (rect, grip) =
                    ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click_and_drag());
                let ink = ui.visuals().weak_text_color();
                icons::paint(ui.painter(), Icon::Grip, rect.shrink(1.0), ink);
                grip
            } else {
                ui.add(
                    egui::Label::new(egui::RichText::new(title).strong().small())
                        .selectable(false)
                        .sense(egui::Sense::click_and_drag()),
                )
            };
            let grip = grip
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(self.tr.tr("panel-drag-hint"));
            let name = self.tr.tr_args("panel-move", &[("name", &full)]);
            grip.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
            if grip.drag_started() {
                self.moving_panel = Some(panel);
            }
            grip.context_menu(|ui| {
                for to in Side::ALL {
                    if panel.takes(to)
                        && to != side
                        && ui.button(self.tr.tr(to.label_key())).clicked()
                    {
                        go = Some((to, false));
                        ui.close();
                    }
                }
            });
            let end = if row {
                egui::Layout::top_down(egui::Align::Center)
            } else {
                egui::Layout::right_to_left(egui::Align::Center)
            };
            ui.with_layout(end, |ui| {
                let name = self.tr.tr_args("panel-fold", &[("name", &full)]);
                let towards = match side {
                    Side::Left => Icon::ChevronLeft,
                    Side::Right => Icon::ChevronRight,
                    Side::Top => Icon::ChevronUp,
                    Side::Bottom => Icon::ChevronDown,
                };
                let button = icons::button(ui, towards, &name);
                if button.clicked() {
                    go = Some((side, true));
                }
            });
        });
        if let Some((side, folded)) = go {
            self.put_panel(panel, side, folded);
        }
    }

    fn panel_body(&mut self, ui: &mut egui::Ui, palette: &Palette, panel: PanelId, side: Side) {
        match panel {
            PanelId::Tools => self.toolbar(ui, palette, side.upright()),
            PanelId::Objects => self.sidebar(ui),
            PanelId::Chat => self.chat_panel(ui),
            PanelId::Properties => self.properties_panel(ui, palette),
            PanelId::History => self.timeline(ui, palette),
        }
    }

    /// While a panel is carried: shows the side it would go to, and puts it
    /// there when let go.
    pub(crate) fn carry_panel(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(panel) = self.moving_panel else {
            return;
        };
        let area = ctx.content_rect();
        let (at, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        let Some(at) = at else {
            self.moving_panel = None;
            return;
        };
        let side = Side::nearest(area, at);
        if down {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            if panel.takes(side) {
                let mut band = area;
                match side {
                    Side::Left => band.max.x = area.left() + 260.0,
                    Side::Right => band.min.x = area.right() - 260.0,
                    Side::Top => band.max.y = area.top() + 90.0,
                    Side::Bottom => band.min.y = area.bottom() - 90.0,
                }
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("panel-drop"),
                ));
                painter.rect_filled(band, 10.0, palette.accent.gamma_multiply(0.18));
                painter.rect_stroke(
                    band,
                    10.0,
                    egui::Stroke::new(2.0, palette.accent),
                    egui::StrokeKind::Inside,
                );
            }
        } else {
            self.moving_panel = None;
            let folded = self.panel_place(panel).1;
            self.put_panel(panel, side, folded);
        }
    }
}

/// What can be done with what is selected, offered right by it.
impl ShapeItApp {
    pub(crate) fn context_commands(&self) -> Vec<CommandId> {
        use shapeit_document::commands::Part;
        let parts = &self.workspace.parts;
        match parts.as_slice() {
            // The way back from seeing one body alone.
            [] if self.workspace.selection.is_empty() && self.workspace.isolation.is_some() => {
                vec![CommandId::ViewIsolate]
            }
            [] if self.workspace.selection.is_empty() => Vec::new(),
            [] if self.workspace.selection.len() > 1 => vec![
                CommandId::MoveBody,
                CommandId::RotateBody,
                CommandId::Copy,
                CommandId::Mirror,
                CommandId::Union,
                CommandId::Subtract,
                CommandId::Intersect,
                CommandId::ViewIsolate,
                CommandId::Delete,
            ],
            [] => vec![
                CommandId::MoveBody,
                CommandId::RotateBody,
                CommandId::Scale,
                CommandId::Copy,
                CommandId::Mirror,
                CommandId::Pattern,
                CommandId::Material,
                CommandId::ViewIsolate,
                CommandId::Delete,
            ],
            _ if parts.iter().all(|(_, p)| matches!(p, Part::Edge(_))) => {
                vec![
                    CommandId::Fillet,
                    CommandId::Chamfer,
                    CommandId::SelectSimilar,
                ]
            }
            [(body, Part::Face(k))] => {
                let flat = self
                    .workspace
                    .built
                    .meshes
                    .get(body)
                    .is_some_and(|m| m.face_info(*k).flat);
                if flat {
                    vec![
                        CommandId::PushPull,
                        CommandId::NewSketch,
                        CommandId::Hole,
                        CommandId::Shell,
                        CommandId::Draft,
                        CommandId::DeleteFaces,
                        CommandId::SelectSimilar,
                    ]
                } else {
                    vec![
                        CommandId::Thread,
                        CommandId::OffsetFaces,
                        CommandId::DeleteFaces,
                        CommandId::SelectSimilar,
                    ]
                }
            }
            _ if parts.iter().all(|(_, p)| matches!(p, Part::Face(_))) => {
                let round = parts.iter().all(|&(body, p)| {
                    let Part::Face(k) = p else { return false };
                    let mesh = self.workspace.built.meshes.get(&body);
                    mesh.is_some_and(|m| !m.face_info(k).flat)
                });
                // A row of holes is threaded or widened all at once.
                let first = if round {
                    CommandId::Thread
                } else {
                    CommandId::Shell
                };
                vec![
                    first,
                    CommandId::OffsetFaces,
                    CommandId::DeleteFaces,
                    CommandId::SelectSimilar,
                ]
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn context_bar(&mut self, ui: &egui::Ui, view: egui::Rect, palette: &Palette) {
        if self.sketch.is_some() || self.feature.is_some() || self.viewport.placing.is_some() {
            return;
        }
        let commands = self.context_commands();
        if commands.is_empty() {
            return;
        }
        let mut chosen = None;
        // In one row with the selection filter; above it only when the
        // view is too narrow for both.
        let size_id = egui::Id::unique("context-bar-size");
        let size: egui::Vec2 = ui
            .ctx()
            .data(|d| d.get_temp(size_id))
            .unwrap_or(egui::vec2(0.0, BAR_HEIGHT));
        let width = size.x;
        let filter: Option<egui::Rect> =
            ui.ctx().data(|d| d.get_temp(egui::Id::unique(FILTER_BAR)));
        let right = filter.map_or(view.left(), |f| f.right());
        let mut left = (view.center().x - width / 2.0).max(right + 8.0);
        let mut top = filter.map_or(view.bottom() - 12.0 - size.y, |f| f.top());
        if left + width > view.right() - 12.0 {
            left = (view.center().x - width / 2.0).max(view.left() + 12.0);
            // Above the island too, which stands over the filter.
            let island: Option<egui::Rect> =
                ui.ctx().data(|d| d.get_temp(egui::Id::unique(ISLAND)));
            top = island.map_or(top, |i| i.top().min(top)) - size.y - 8.0;
        }
        let area = egui::Area::new(egui::Id::unique("context-bar"))
            // By its top, as the filter is, so the two stand level.
            .fixed_pos(egui::pos2(left, top))
            .constrain_to(view)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                bar_frame(palette).show(ui, |ui| {
                    ui.set_max_width((view.width() - 32.0).max(160.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.set_min_height(BAR_BUTTON);
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, id) in commands.into_iter().enumerate() {
                            let Some(command) = shapeit_commands::find(id) else {
                                continue;
                            };
                            // Deleting stands apart from the rest.
                            if i > 0 && id == CommandId::Delete {
                                ui.separator();
                            }
                            let name = self.tr.tr(command.label_key);
                            let ink = if id == CommandId::Delete {
                                palette.danger
                            } else {
                                palette.text
                            };
                            if action(ui, palette, id, &name, ink).clicked() {
                                chosen = Some(id);
                            }
                        }
                    });
                });
            });
        let shown = area.response.rect.size();
        if (shown - size).length() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(size_id, shown));
            ui.ctx().request_repaint();
        }
        if let Some(id) = chosen {
            self.run_command(ui.ctx(), id);
        }
    }
}

/// The height of the bars along the bottom of the view.
pub(crate) const BAR_HEIGHT: f32 = 30.0;

/// The side of a button in them: they show icons, the names on hover.
pub(crate) const BAR_BUTTON: f32 = BAR_HEIGHT - 6.0;

/// Where the selection filter stands, for the actions to stand beside it.
pub(crate) const FILTER_BAR: &str = "filter-bar";
/// Where the island of view switches stands.
pub(crate) const ISLAND: &str = "view-island";

/// The look the bars along the bottom of the view share.
pub(crate) fn bar_frame(palette: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.surface_raised)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(6, 3))
}

/// An action of what is picked, as its icon.
fn action(
    ui: &mut egui::Ui,
    palette: &Palette,
    id: CommandId,
    name: &str,
    ink: egui::Color32,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(BAR_BUTTON), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let fill = if response.hovered() {
        palette.surface_sunken
    } else {
        palette.surface_raised
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    crate::toolbar::paint(
        ui.painter(),
        id,
        rect.shrink(4.0),
        ink,
        palette.accent.gamma_multiply(0.6),
        fill,
    );
    response.on_hover_text(name)
}
