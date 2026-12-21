//! `shapeit --measure <file>`: start, draw, stay idle, write the numbers
//! the budgets of `BUDGET.toml` are checked against, and close.

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What to measure and where to write it.
#[derive(Clone, Debug)]
pub struct Measure {
    pub out: PathBuf,
    /// When the process started; cold start is counted from here.
    pub started: Instant,
}

/// Time for the window to settle after the first frame (fonts, layout
/// passes) before idle frames are counted.
const SETTLE: Duration = Duration::from_secs(1);
/// How long the window is left alone.
const IDLE: Duration = Duration::from_secs(5);
/// System timers may fire this much early; such a frame is the closing
/// wake-up, not an idle one.
const TIMER_SLACK: Duration = Duration::from_millis(100);

enum Phase {
    FirstFrame,
    Settling {
        until: Instant,
    },
    /// `input_before`: the last frame had input; its follow-up frame is
    /// part of the answer to it, not idle work.
    Idle {
        from: Instant,
        frames: u32,
        input_before: bool,
    },
    Done,
}

/// The measurement under way, advanced once per frame.
pub struct Measuring {
    measure: Measure,
    phase: Phase,
    cold_start_ms: f64,
}

/// What a measurement found.
#[derive(Debug, PartialEq)]
pub struct Results {
    pub cold_start_ms: f64,
    /// Frames drawn per minute while nothing happened.
    pub idle_wakeups: f64,
    pub idle_memory_mb: f64,
}

impl Results {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"cold_start\":{:.1},\"idle_wakeups\":{:.1},\"idle_memory\":{:.1}}}\n",
            self.cold_start_ms, self.idle_wakeups, self.idle_memory_mb
        )
    }
}

impl Measuring {
    pub fn new(measure: Measure) -> Self {
        Self {
            measure,
            phase: Phase::FirstFrame,
            cold_start_ms: 0.0,
        }
    }

    /// Called at the start of every frame; returns the results when the
    /// measurement is over.
    pub fn frame(&mut self, ctx: &eframe::egui::Context) -> Option<(PathBuf, Results)> {
        let now = Instant::now();
        match &mut self.phase {
            Phase::FirstFrame => {
                self.cold_start_ms =
                    now.duration_since(self.measure.started).as_secs_f64() * 1000.0;
                self.phase = Phase::Settling {
                    until: now + SETTLE,
                };
                ctx.request_repaint_after(SETTLE);
                None
            }
            Phase::Settling { until } => {
                if now >= *until {
                    self.phase = Phase::Idle {
                        from: now,
                        frames: 0,
                        input_before: false,
                    };
                    // The one wake-up that ends the measurement.
                    ctx.request_repaint_after(IDLE);
                } else {
                    ctx.request_repaint_after(*until - now);
                }
                None
            }
            Phase::Idle {
                from,
                frames,
                input_before,
            } => {
                let elapsed = now.duration_since(*from);
                if elapsed + TIMER_SLACK < IDLE {
                    // The budget is for frames nobody asked for: the user
                    // or the system moving the pointer over the window is
                    // input, not idle.
                    let input = ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving());
                    if !input && !*input_before {
                        *frames += 1;
                    }
                    *input_before = input;
                    // Keep the closing wake-up, whatever this frame did.
                    ctx.request_repaint_after(IDLE - elapsed);
                    return None;
                }
                let minutes = now.duration_since(*from).as_secs_f64() / 60.0;
                let results = Results {
                    cold_start_ms: self.cold_start_ms,
                    idle_wakeups: f64::from(*frames) / minutes,
                    idle_memory_mb: memory_stats::memory_stats()
                        .map(|m| m.physical_mem as f64 / (1024.0 * 1024.0))
                        .unwrap_or_default(),
                };
                self.phase = Phase::Done;
                Some((self.measure.out.clone(), results))
            }
            Phase::Done => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_one_line_of_json() {
        let r = Results {
            cold_start_ms: 412.25,
            idle_wakeups: 0.0,
            idle_memory_mb: 96.5,
        };
        assert_eq!(
            r.to_json(),
            "{\"cold_start\":412.2,\"idle_wakeups\":0.0,\"idle_memory\":96.5}\n"
        );
    }
}
