//! The islands of buttons over the view: each is carried by its grip to any
//! side, stays where along it it was let go, upright on the left and the
//! right; islands on one side stand one after another and never overlap.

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
    /// What a click picks.
    Filter,
    /// The switches of what the view shows.
    Switches,
    /// What can be done with what is selected.
    Actions,
}

impl Isle {
    const ALL: [Isle; 3] = [Isle::Filter, Isle::Switches, Isle::Actions];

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
        Slot {
            side: Side::Bottom,
            at: if self == Isle::Actions { 500 } else { 0 },
        }
    }
}

/// Where an island was put: a side, and how far along it the middle of the
/// island was let go, in thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub side: Side,
    pub at: u16,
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
            at: place.at.min(1000),
        }
    }

    pub(crate) fn keep(self, settings: &mut Settings, isle: Isle) {
        settings.islands.insert(
            isle.name().to_owned(),
            IslandPlace {
                side: self.side.name().to_owned(),
                at: self.at,
            },
        );
    }

    /// The slot under `at`: the nearest side and how far along it, drawn to
    /// the two ends and the middle.
    fn nearest(view: Rect, at: Pos2) -> Slot {
        let side = Side::nearest(view, at);
        let part = along(view, side, at);
        let at = if part < 60 {
            0
        } else if part > 940 {
            1000
        } else if part.abs_diff(500) < 30 {
            500
        } else {
            part
        };
        Slot { side, at }
    }
}

/// How far along `side` the point `at` is, in thousandths.
fn along(view: Rect, side: Side, at: Pos2) -> u16 {
    let part = if side.upright() {
        (at.y - view.top()) / view.height().max(1.0)
    } else {
        (at.x - view.left()) / view.width().max(1.0)
    };
    (part.clamp(0.0, 1.0) * 1000.0).round() as u16
}

/// The bottom left corner, where the filter and the switches start out.
impl Default for Slot {
    fn default() -> Self {
        Isle::Filter.home()
    }
}

/// Where each island stands. Those of one side keep the order of their
/// places and make way for one another, on a further row when the side is
/// full; the upright ones fit between those along the top and the bottom.
pub(crate) fn arrange(view: Rect, islands: &[(Isle, Slot, Vec2)]) -> Vec<(Isle, Rect)> {
    let mut placed: Vec<(Isle, Rect)> = Vec::new();
    for side in [Side::Bottom, Side::Top, Side::Left, Side::Right] {
        let upright = side.upright();
        let mut mine: Vec<&(Isle, Slot, Vec2)> =
            islands.iter().filter(|i| i.1.side == side).collect();
        mine.sort_by_key(|i| (i.1.at, Isle::ALL.iter().position(|&a| a == i.0)));
        let long = |size: Vec2| if upright { size.y } else { size.x };
        let thick = |size: Vec2| if upright { size.x } else { size.y };
        let length = if upright { view.height() } else { view.width() };
        let (mut start, mut end) = (EDGE, length - EDGE);
        if upright {
            // Clear of what stands along the top and the bottom in the way.
            let wide = mine.iter().map(|i| thick(i.2)).fold(0.0, f32::max);
            let from = match side {
                Side::Left => view.left() + EDGE,
                _ => view.right() - EDGE - wide,
            };
            for (_, r) in &placed {
                if r.right() > from && r.left() < from + wide {
                    if r.center().y > view.center().y {
                        end = end.min(r.top() - view.top() - GAP);
                    } else {
                        start = start.max(r.bottom() - view.top() + GAP);
                    }
                }
            }
        }
        let mut out = EDGE;
        let mut rest = mine.as_slice();
        while !rest.is_empty() {
            // As many as fit side by side, one at least.
            let mut used = 0.0;
            let mut count = 0;
            for i in rest {
                let more = long(i.2) + if count > 0 { GAP } else { 0.0 };
                if count > 0 && used + more > end - start {
                    break;
                }
                used += more;
                count += 1;
            }
            let (row, further) = rest.split_at(count);
            rest = further;
            let mut at = Vec::with_capacity(row.len());
            let mut free = start;
            for i in row {
                let wanted = f32::from(i.1.at) / 1000.0 * length - long(i.2) / 2.0;
                let here = wanted.max(free);
                free = here + long(i.2) + GAP;
                at.push(here);
            }
            let mut limit = end;
            for (here, i) in at.iter_mut().zip(row).rev() {
                *here = here.min(limit - long(i.2)).max(start);
                limit = *here - GAP;
            }
            for (&here, &&(isle, _, size)) in at.iter().zip(row) {
                let min = match side {
                    Side::Bottom => pos2(view.left() + here, view.bottom() - out - size.y),
                    Side::Top => pos2(view.left() + here, view.top() + out),
                    Side::Left => pos2(view.left() + out, view.top() + here),
                    Side::Right => pos2(view.right() - out - size.x, view.top() + here),
                };
                placed.push((isle, Rect::from_min_size(min, size)));
            }
            out += row.iter().map(|i| thick(i.2)).fold(0.0, f32::max) + GAP;
        }
    }
    placed
}

/// An island as it was last drawn.
#[derive(Clone, Copy)]
struct Stand {
    slot: Slot,
    size: Vec2,
    frame: u64,
}

fn stand_id(isle: Isle) -> egui::Id {
    egui::Id::unique(("island-stand", isle.name()))
}

/// The other islands on screen, as of this frame or the last.
fn others(ctx: &egui::Context, isle: Isle) -> Vec<(Isle, Slot, Vec2)> {
    let now = ctx.cumulative_frame_nr();
    Isle::ALL
        .into_iter()
        .filter(|&other| other != isle)
        .filter_map(|other| {
            let stand: Stand = ctx.data(|d| d.get_temp(stand_id(other)))?;
            (stand.frame + 1 >= now).then_some((other, stand.slot, stand.size))
        })
        .collect()
}

/// Where `isle` stands among the others.
fn rect_of(view: Rect, mut islands: Vec<(Isle, Slot, Vec2)>, isle: (Isle, Slot, Vec2)) -> Rect {
    islands.push(isle);
    arrange(view, &islands)
        .into_iter()
        .find(|(i, _)| *i == isle.0)
        .map_or(Rect::from_min_size(view.min, isle.2), |(_, r)| r)
}

/// The new places when `isle` is let go at `pointer`: its own, and for the
/// others on that side where they stand now, so that it goes before or
/// after each as it was dropped.
fn dropped(ctx: &egui::Context, view: Rect, isle: Isle, pointer: Pos2) -> Vec<(Isle, Slot)> {
    let slot = Slot::nearest(view, pointer);
    let mut places: Vec<(Isle, Slot)> = others(ctx, isle)
        .into_iter()
        .filter(|o| o.1.side == slot.side)
        .filter_map(|(other, old, _)| {
            let rect: Rect = ctx.data(|d| d.get_temp(rect_id(other)))?;
            let at = along(view, old.side, rect.center());
            Some((other, Slot { side: old.side, at }))
        })
        .collect();
    places.push((isle, slot));
    places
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

/// Draws an island where its slot says, clear of the others. `content` is
/// told whether the island stands upright. Returns the new places when it
/// was carried somewhere.
pub(crate) fn show(
    ctx: &egui::Context,
    palette: &Palette,
    tr: &Localizer,
    (isle, slot): (Isle, Slot),
    view: Rect,
    content: impl FnOnce(&mut egui::Ui, bool),
) -> Vec<(Isle, Slot)> {
    let id = isle.id();
    let seen: Option<Vec2> = ctx.data(|d| d.get_temp(id));
    let size = seen.unwrap_or(UNSEEN);
    let carried: Option<Pos2> = ctx.data(|d| d.get_temp(id));
    let at = match carried {
        Some(pointer) => pointer - size / 2.0,
        None => rect_of(view, others(ctx, isle), (isle, slot, size)).min,
    };
    let upright = slot.side.upright();
    let mut moved = Vec::new();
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
                            moved = dropped(ctx, view, isle, pointer);
                            ctx.data_mut(|d| d.remove_temp::<Pos2>(id));
                        } else if handle.dragged() {
                            ctx.data_mut(|d| d.insert_temp(id, pointer));
                            preview(ctx, palette, view, isle, pointer, size);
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
    let frame = ctx.cumulative_frame_nr();
    let before: Option<Stand> = ctx.data(|d| d.get_temp(stand_id(isle)));
    ctx.data_mut(|d| {
        d.insert_temp(rect_id(isle), now);
        // The others close up behind one that is being carried.
        if carried.is_some() {
            d.remove::<Stand>(stand_id(isle));
        } else {
            let stand = Stand {
                slot,
                size: now.size(),
                frame,
            };
            d.insert_temp(stand_id(isle), stand);
        }
    });
    // One that has moved or changed makes the others look again.
    if before.is_none_or(|b| b.slot != slot || (b.size - now.size()).length() > 0.5) {
        ctx.request_repaint();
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

/// Where a card of `width` stands in the top right corner of the view: beside
/// an island on the right edge and under one along the top, never over either.
pub(crate) fn card_corner(ctx: &egui::Context, view: Rect, width: f32) -> Pos2 {
    let islands: Vec<Rect> = Isle::ALL
        .into_iter()
        .filter_map(|isle| ctx.data(|d| d.get_temp::<Rect>(rect_id(isle))))
        .collect();
    beside(view, width, &islands)
}

fn beside(view: Rect, width: f32, islands: &[Rect]) -> Pos2 {
    let right = islands
        .iter()
        .filter(|r| r.height() > r.width() && r.right() > view.right() - 2.0 * EDGE - r.width())
        .fold(view.right() - EDGE, |right, r| right.min(r.left() - GAP));
    let left = (right - width).max(view.left() + EDGE);
    let top = islands
        .iter()
        .filter(|r| r.width() >= r.height() && r.center().y < view.center().y)
        .filter(|r| r.right() > left && r.left() < right)
        .fold(view.top() + 8.0, |top, r| top.max(r.bottom() + GAP));
    pos2(left, top)
}

/// Shows where the carried island would go.
fn preview(
    ctx: &egui::Context,
    palette: &Palette,
    view: Rect,
    isle: Isle,
    pointer: Pos2,
    size: Vec2,
) {
    let slot = Slot::nearest(view, pointer);
    // Turned to suit the side.
    let size = if slot.side.upright() == (size.y > size.x) {
        size
    } else {
        vec2(size.y, size.x)
    };
    let rect = rect_of(view, others(ctx, isle), (isle, slot, size));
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

    fn slot(side: Side, at: u16) -> Slot {
        Slot { side, at }
    }

    fn apart(placed: &[(Isle, Rect)]) {
        for (i, (_, a)) in placed.iter().enumerate() {
            assert!(VIEW.contains_rect(*a), "{a:?}");
            for (_, b) in &placed[i + 1..] {
                assert!(!a.intersects(*b), "{a:?} {b:?}");
            }
        }
    }

    fn find(placed: &[(Isle, Rect)], isle: Isle) -> Rect {
        placed
            .iter()
            .find(|p| p.0 == isle)
            .map(|p| p.1)
            .unwrap_or(Rect::NOTHING)
    }

    #[test]
    fn a_card_stands_clear_of_the_islands() {
        assert_eq!(beside(VIEW, 200.0, &[]), pos2(688.0, 58.0));
        let right = Rect::from_min_size(pos2(858.0, 200.0), vec2(30.0, 160.0));
        let top = Rect::from_min_size(pos2(600.0, 62.0), vec2(160.0, 32.0));
        assert_eq!(beside(VIEW, 200.0, &[right]), pos2(650.0, 58.0));
        assert_eq!(beside(VIEW, 200.0, &[right, top]), pos2(650.0, 102.0));
        // One along the bottom is not in the way.
        let low = Rect::from_min_size(pos2(700.0, 600.0), vec2(160.0, 32.0));
        assert_eq!(beside(VIEW, 200.0, &[low]), pos2(688.0, 58.0));
    }

    #[test]
    fn islands_stand_one_after_another() {
        let bar = vec2(160.0, 32.0);
        // All at one place: side by side from there, in their order.
        let all: Vec<_> = Isle::ALL.map(|i| (i, slot(Side::Bottom, 0), bar)).into();
        let placed = arrange(VIEW, &all);
        apart(&placed);
        assert_eq!(find(&placed, Isle::Filter).min, pos2(112.0, 606.0));
        assert_eq!(find(&placed, Isle::Switches).min, pos2(280.0, 606.0));
        assert_eq!(find(&placed, Isle::Actions).min, pos2(448.0, 606.0));
        // At the far end the earlier ones give way backwards.
        let all: Vec<_> = Isle::ALL.map(|i| (i, slot(Side::Top, 1000), bar)).into();
        let placed = arrange(VIEW, &all);
        apart(&placed);
        assert_eq!(find(&placed, Isle::Actions).right(), VIEW.right() - EDGE);
        assert_eq!(find(&placed, Isle::Filter).top(), VIEW.top() + EDGE);
        // Too long for one row: the last goes further in.
        let long = vec2(500.0, 32.0);
        let placed = arrange(
            VIEW,
            &[
                (Isle::Filter, slot(Side::Bottom, 0), long),
                (Isle::Switches, slot(Side::Bottom, 0), long),
            ],
        );
        apart(&placed);
        assert!(find(&placed, Isle::Switches).bottom() < find(&placed, Isle::Filter).top());
        // Where it was let go, not at one of a few places.
        let placed = arrange(
            VIEW,
            &[(Isle::Filter, slot(Side::Left, 300), vec2(32.0, 160.0))],
        );
        assert_eq!(find(&placed, Isle::Filter).center().y, VIEW.top() + 180.0);
        // An upright one stays clear of the row along the bottom.
        let placed = arrange(
            VIEW,
            &[
                (Isle::Filter, slot(Side::Bottom, 0), bar),
                (Isle::Switches, slot(Side::Left, 1000), vec2(32.0, 160.0)),
            ],
        );
        apart(&placed);
        assert_eq!(find(&placed, Isle::Switches).left(), VIEW.left() + EDGE);
    }

    #[test]
    fn a_dropped_island_keeps_the_place_it_was_let_go() {
        assert_eq!(
            Slot::nearest(VIEW, pos2(110.0, 230.0)),
            slot(Side::Left, 300)
        );
        assert_eq!(
            Slot::nearest(VIEW, pos2(890.0, 55.0)),
            slot(Side::Top, 1000)
        );
        let mut settings = Settings::default();
        assert_eq!(Slot::of(&settings, Isle::Actions), Isle::Actions.home());
        slot(Side::Left, 730).keep(&mut settings, Isle::Actions);
        assert_eq!(Slot::of(&settings, Isle::Actions), slot(Side::Left, 730));
    }
}
