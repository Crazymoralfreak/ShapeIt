//! How long frames take: shown in a corner of the view when asked for, and
//! the slow ones written to the diagnostic log with what was being done, so
//! that a slowness is found without anybody having to report it.

use std::collections::{BTreeMap, VecDeque};

use eframe::egui;

use shapeit_document::StepId;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

/// A frame longer than this is below 60 a second.
const SLOW_MS: f32 = 1000.0 / 60.0;

/// How long frames are remembered for the figures shown, seconds.
const RECENT: f64 = 2.0;

/// A slowness written once is not written again for this long, seconds,
/// unless it grew twice as long.
const QUIET: f64 = 30.0;

/// A rebuild longer than this is written down too, seconds.
const SLOW_REBUILD: f64 = 1.0;

/// The mode the window is in and what the user is doing in it.
type Doing = (&'static str, &'static str);

#[derive(Default)]
pub(crate) struct Frames {
    /// When each recent frame was, and its time in milliseconds.
    recent: VecDeque<(f64, f32)>,
    /// What the frame last drawn was doing.
    doing: Option<Doing>,
    content: u64,
    selection: Vec<StepId>,
    /// When each slowness was last written, and how long it was.
    written: BTreeMap<Doing, (f64, f32)>,
    busy_since: Option<f64>,
}

impl ShapeItApp {
    /// Takes the time the processor spent on the frame before this one.
    pub(crate) fn note_frame(&mut self, now: f64, seconds: f32) {
        let ms = seconds * 1000.0;
        self.frames.recent.push_back((now, ms));
        while self
            .frames
            .recent
            .front()
            .is_some_and(|f| now - f.0 > RECENT)
        {
            self.frames.recent.pop_front();
        }
        let Some(doing) = self.frames.doing else {
            return;
        };
        if ms <= SLOW_MS {
            return;
        }
        let said = self.frames.written.get(&doing);
        if said.is_some_and(|&(at, was)| now - at < QUIET && ms < was * 2.0) {
            return;
        }
        self.frames.written.insert(doing, (now, ms));
        let (mode, action) = doing;
        let steps = self.workspace.document().steps.len();
        self.note_slow(&format!(
            "slow frame {ms:.0} ms: {mode}, {action} ({steps} steps)"
        ));
    }

    /// Looks at what this frame was about, for the time the next one brings.
    pub(crate) fn note_doing(&mut self, ctx: &egui::Context) {
        let mode = if self.sketch.is_some() {
            "sketch"
        } else if self.feature.is_some() {
            "card"
        } else {
            "view"
        };
        let now = ctx.input(|i| i.time);
        match (self.workspace.busy(), self.frames.busy_since) {
            (true, None) => self.frames.busy_since = Some(now),
            (false, Some(since)) => {
                self.frames.busy_since = None;
                if now - since > SLOW_REBUILD {
                    let spent = self.workspace.built.spent;
                    let line = format!(
                        "slow rebuild {:.1} s: {mode} (history {:.1}, shapes {:.1}, threads {:.1})",
                        now - since,
                        spent.history.as_secs_f64(),
                        spent.shapes.as_secs_f64(),
                        spent.threads.as_secs_f64(),
                    );
                    self.note_slow(&line);
                }
            }
            _ => {}
        }
        let action = if self.frames.doing.is_some_and(|d| d.0 != mode) {
            "entering"
        } else if self.frames.content != self.workspace.content {
            "model changed"
        } else if self.frames.selection != self.workspace.selection {
            "picking"
        } else {
            ctx.input(|i| {
                if i.pointer.primary_down() {
                    "dragging"
                } else if i.pointer.any_down() {
                    "turning the view"
                } else if i.smooth_scroll_delta().y != 0.0 {
                    "zooming"
                } else if i.pointer.is_moving() {
                    "pointing"
                } else {
                    "still"
                }
            })
        };
        self.frames.doing = Some((mode, action));
        self.frames.content = self.workspace.content;
        self.frames.selection.clone_from(&self.workspace.selection);
    }

    /// The figures in the corner of the view, when the settings ask for them.
    pub(crate) fn frame_figures(&self, ctx: &egui::Context, palette: &Palette) {
        if !self.settings.show_frames || self.frames.recent.is_empty() {
            return;
        }
        let Some(area) = self.viewport.last.as_ref().map(|l| l.0) else {
            return;
        };
        let times = self.frames.recent.iter().map(|f| f.1);
        let mean = times.clone().sum::<f32>() / self.frames.recent.len() as f32;
        let worst = times.fold(0.0, f32::max);
        let text = self.tr.tr_args(
            "frames-shown",
            &[
                ("fps", &format!("{:.0}", 1000.0 / mean.max(0.1))),
                ("ms", &format!("{worst:.0}")),
            ],
        );
        let colour = if worst > SLOW_MS {
            palette.warning
        } else {
            palette.text_muted
        };
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("frame-figures"),
        ))
        .text(
            area.right_bottom() + egui::vec2(-8.0, -6.0),
            egui::Align2::RIGHT_BOTTOM,
            text,
            egui::FontId::proportional(11.0),
            colour,
        );
    }
}
