//! The islands of buttons over the view: each is carried by its grip to any
//! side, stands at the start, the middle or the end of it, upright on the
//! left and the right, and makes way for the ones already there.

use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};
use shapeit_i18n::Localizer;
use shapeit_settings::{IslandPlace, Settings};
use shapeit_ui_kit::Palette;

use crate::layout::Side;

/// Between an island and the edge of the view, and between two islands.
const EDGE: f32 = 12.0;
const GAP: f32 = 8.0;
/// The size an island is taken to have before it was first drawn.
const UNSEEN: Vec2 = vec2(30.0, 30.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Isle {
    /// The switches of what the view shows.
    Switches,
    /// What a click picks.
    Filter,
    /// What can be done with what is selected.
    Actions,
}

impl Isle {
    fn name(self) -> &'static str {
        match self {
            Isle::Switches => "switches",
            Isle::Filter => "filter",
            Isle::Actions => "actions",
        }
    }

    pub(crate) fn id(self) -> egui::Id {
        egui::Id::unique(("island", self.name()))
    }

    pub(crate) fn home(self) -> Slot {
        let along = match self {
            Isle::Actions => Along::Middle,
            _ => Along::Start,
        };
        Slot {
            side: Side::Bottom,
            along,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    /// The left of the top and the bottom, the top of the sides.
    Start,
    Middle,
    End,
}

impl Along {
    const ALL: [Along; 3] = [Along::Start, Along::Middle, Along::End];

    fn name(self) -> &'static str {
        match self {
            Along::Start => "start",
            Along::Middle => "middle",
            Along::End => "end",
        }
    }
}

/// Where an island stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub side: Side,
    pub along: Along,
}

impl Slot {
    /// Where the user put `isle`, its home if nowhere.
    pub(crate) fn of(settings: &Settings, isle: Isle) -> Slot {
        let home = isle.home();
        let Some(place) = settings.islands.get(isle.name()) else {
            return home;
        };
        Slot {
            side: Side::ALL
                .into_iter()
                .find(|s| s.name() == place.side)
                .unwrap_or(home.side),
            along: Along::ALL
                .into_iter()
                .find(|a| a.name() == place.along)
                .unwrap_or(home.along),
        }
    }

    pub(crate) fn keep(self, settings: &mut Settings, isle: Isle) {
        settings.islands.insert(
            isle.name().to_owned(),
            IslandPlace {
                side: self.side.name().to_owned(),
                along: self.along.name().to_owned(),
            },
        );
    }

    /// The slot nearest `at`: the nearest side and the third of it.
    fn nearest(view: Rect, at: Pos2) -> Slot {
        let side = Side::nearest(view, at);
        let part = if side.upright() {
            (at.y - view.top()) / view.height().max(1.0)
        } else {
            (at.x - view.left()) / view.width().max(1.0)
        };
        let along = if part < 1.0 / 3.0 {
            Along::Start
        } else if part > 2.0 / 3.0 {
            Along::End
        } else {
            Along::Middle
        };
        Slot { side, along }
    }
}

/// The bottom left corner, where the filter and the switches start out.
impl Default for Slot {
    fn default() -> Self {
        Isle::Filter.home()
    }
}

/// Where an island of `size` in `slot` stands, clear of those `taken`: past
/// them along the side, or else further from the edge. One in the same slot
/// is stacked over.
pub(crate) fn position(view: Rect, slot: Slot, size: Vec2, taken: &[(Option<Slot>, Rect)]) -> Pos2 {
    let upright = slot.side.upright();
    let (room, long) = if upright {
        (view.height(), size.y)
    } else {
        (view.width(), size.x)
    };
    let along = match slot.along {
        Along::Start => EDGE,
        Along::Middle => (room - long) / 2.0,
        Along::End => room - long - EDGE,
    };
    let at = |along: f32, out: f32| match slot.side {
        Side::Bottom => pos2(view.left() + along, view.bottom() - out - size.y),
        Side::Top => pos2(view.left() + along, view.top() + out),
        Side::Left => pos2(view.left() + out, view.top() + along),
        Side::Right => pos2(view.right() - out - size.x, view.top() + along),
    };
    let (mut along, mut out) = (along, EDGE);
    // Each obstacle moves it once or twice; more means there is no room.
    for _ in 0..taken.len() * 2 + 1 {
        let here = Rect::from_min_size(at(along, out), size);
        let Some((other, rect)) = taken
            .iter()
            .find(|(_, r)| r.expand(GAP - 1.0).intersects(here))
        else {
            break;
        };
        let past = if upright {
            rect.bottom() - view.top() + GAP
        } else {
            rect.right() - view.left() + GAP
        };
        if *other != Some(slot) && past > along && past + long <= room - EDGE {
            along = past;
        } else {
            out = GAP
                + match slot.side {
                    Side::Bottom => view.bottom() - rect.top(),
                    Side::Top => rect.bottom() - view.top(),
                    Side::Left => rect.right() - view.left(),
                    Side::Right => view.right() - rect.left(),
                };
        }
    }
    at(along, out)
}

/// The six dots an island is carried by.
fn grip(ui: &mut egui::Ui, palette: &Palette, upright: bool, hint: &str) -> egui::Response {
    let size = if upright {
        vec2(crate::layout::BAR_BUTTON, 10.0)
    } else {
        vec2(10.0, crate::layout::BAR_BUTTON)
    };
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    let ink = if response.hovered() || response.dragged() {
        palette.text
    } else {
        palette.text_muted
    };
    let step = if upright {
        vec2(5.0, 0.0)
    } else {
        vec2(0.0, 5.0)
    };
    let across = if upright {
        vec2(0.0, 4.0)
    } else {
        vec2(4.0, 0.0)
    };
    for i in -1_i8..=1 {
        for j in [-0.5, 0.5] {
            ui.painter()
                .circle_filled(rect.center() + step * f32::from(i) + across * j, 1.2, ink);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::Grab)
}

/// Draws an island where its slot says, clear of those `taken`, and adds it
/// to them. `content` is told whether the island stands upright. Returns
/// the slot it was let go in, when it was carried somewhere.
pub(crate) fn show(
    ctx: &egui::Context,
    palette: &Palette,
    tr: &Localizer,
    (isle, slot): (Isle, Slot),
    view: Rect,
    taken: &mut Vec<(Option<Slot>, Rect)>,
    content: impl FnOnce(&mut egui::Ui, bool),
) -> Option<Slot> {
    let id = isle.id();
    let seen: Option<Vec2> = ctx.data(|d| d.get_temp(id));
    let size = seen.unwrap_or(UNSEEN);
    let carried: Option<Pos2> = ctx.data(|d| d.get_temp(id));
    let at = match carried {
        Some(pointer) => pointer - size / 2.0,
        None => position(view, slot, size, taken),
    };
    let upright = slot.side.upright();
    let mut moved = None;
    let area = egui::Area::new(id)
        .fixed_pos(at)
        .constrain_to(view)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            crate::layout::bar_frame(palette).show(ui, |ui| {
                let layout = if upright {
                    egui::Layout::top_down(egui::Align::Center)
                } else {
                    egui::Layout::left_to_right(egui::Align::Center)
                };
                // No wider than the view; along the bottom the buttons wrap.
                let layout = layout.with_main_wrap(!upright);
                let most = vec2(
                    (view.width() - 32.0).max(160.0),
                    (view.height() - 32.0).max(160.0),
                );
                let first = if upright {
                    vec2(crate::layout::BAR_BUTTON, most.y)
                } else {
                    vec2(most.x, crate::layout::BAR_BUTTON)
                };
                ui.allocate_ui_with_layout(first, layout, |ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                    let handle = grip(ui, palette, upright, &tr.tr("island-move"))
                        .on_hover_text(tr.tr("island-move"));
                    if let Some(pointer) = handle.interact_pointer_pos() {
                        if handle.drag_stopped() {
                            moved = Some(Slot::nearest(view, pointer));
                            ctx.data_mut(|d| d.remove_temp::<Pos2>(id));
                        } else if handle.dragged() {
                            ctx.data_mut(|d| d.insert_temp(id, pointer));
                            preview(ctx, palette, view, Slot::nearest(view, pointer), size);
                        }
                    }
                    content(ui, upright);
                });
            });
        });
    let now = area.response.rect;
    // The next frame places it by the size it turned out to have.
    if seen.is_none_or(|s| (s - now.size()).length() > 0.5) {
        ctx.data_mut(|d| d.insert_temp(id, now.size()));
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(rect_id(isle), now));
    if carried.is_none() {
        taken.push((Some(slot), now));
    }
    moved
}

/// Where the island was last drawn.
pub(crate) fn rect_id(isle: Isle) -> egui::Id {
    egui::Id::unique(("island-rect", isle.name()))
}

/// The lowest a note in the bottom left corner may reach and stay clear of
/// the islands standing there.
pub(crate) fn above(ctx: &egui::Context, view: Rect) -> f32 {
    [Isle::Switches, Isle::Filter, Isle::Actions]
        .into_iter()
        .filter_map(|isle| ctx.data(|d| d.get_temp::<Rect>(rect_id(isle))))
        .filter(|r| r.left() < view.left() + 320.0 && r.top() > view.center().y)
        .fold(view.bottom() - EDGE, |low, r| low.min(r.top() - GAP))
}

/// Shows where the carried island would go.
fn preview(ctx: &egui::Context, palette: &Palette, view: Rect, slot: Slot, size: Vec2) {
    // Turned to suit the side.
    let size = if slot.side.upright() == (size.y > size.x) {
        size
    } else {
        vec2(size.y, size.x)
    };
    let rect = Rect::from_min_size(position(view, slot, size, &[]), size);
    let front = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("island-drop"),
    ));
    front.rect_filled(rect, 10.0, palette.accent.gamma_multiply(0.18));
    front.rect_stroke(
        rect,
        10.0,
        egui::Stroke::new(2.0, palette.accent),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Rect = Rect {
        min: pos2(100.0, 50.0),
        max: pos2(900.0, 650.0),
    };

    fn slot(side: Side, along: Along) -> Slot {
        Slot { side, along }
    }

    fn placed(taken: &mut Vec<(Option<Slot>, Rect)>, at: Slot, size: Vec2) -> Rect {
        let rect = Rect::from_min_size(position(VIEW, at, size, taken), size);
        taken.push((Some(at), rect));
        rect
    }

    #[test]
    fn islands_make_way_for_each_other() {
        let mut taken = Vec::new();
        let start = slot(Side::Bottom, Along::Start);
        let filter = placed(&mut taken, start, vec2(160.0, 32.0));
        assert_eq!(filter.min, pos2(112.0, 606.0));
        // The same place: over the first.
        let switches = placed(&mut taken, start, vec2(160.0, 32.0));
        assert_eq!(switches.min, pos2(112.0, 566.0));
        // A long one in the middle: past them in the same row.
        let actions = placed(
            &mut taken,
            slot(Side::Bottom, Along::Middle),
            vec2(600.0, 32.0),
        );
        assert_eq!(actions.min, pos2(280.0, 606.0));
        // Upright on the right, at its end.
        let right = placed(&mut taken, slot(Side::Right, Along::End), vec2(32.0, 200.0));
        assert!(right.max.x <= VIEW.right() - EDGE && right.max.y <= VIEW.bottom());
        for (i, (_, a)) in taken.iter().enumerate() {
            for (_, b) in &taken[i + 1..] {
                assert!(!a.intersects(*b), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_dropped_island_takes_the_nearest_side_and_third() {
        assert_eq!(
            Slot::nearest(VIEW, pos2(110.0, 340.0)),
            slot(Side::Left, Along::Middle)
        );
        assert_eq!(
            Slot::nearest(VIEW, pos2(850.0, 60.0)),
            slot(Side::Top, Along::End)
        );
        let mut settings = Settings::default();
        assert_eq!(Slot::of(&settings, Isle::Actions), Isle::Actions.home());
        slot(Side::Left, Along::End).keep(&mut settings, Isle::Actions);
        assert_eq!(
            Slot::of(&settings, Isle::Actions),
            slot(Side::Left, Along::End)
        );
    }
}
