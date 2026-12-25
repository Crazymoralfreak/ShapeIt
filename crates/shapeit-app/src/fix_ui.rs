//! Fixing a body as it is: asked for from the menu, or offered when the
//! steps of one take long to build.

use std::time::Duration;

use eframe::egui;

use shapeit_document::StepId;
use shapeit_document::commands::effect;
use shapeit_document::fix::{NotFixed, fix};

use crate::ShapeItApp;

#[derive(Default)]
pub(crate) struct Fixing {
    /// The body asked about, with how many steps would go.
    ask: Option<(StepId, usize)>,
    /// The body offered in the notices.
    pub(crate) offer: Option<StepId>,
    /// Bodies already offered, each once in a run.
    offered: std::collections::BTreeSet<StepId>,
}

impl ShapeItApp {
    /// The body as built and the document with its history given up.
    fn fixed(&self, body: StepId) -> Result<shapeit_document::Document, NotFixed> {
        let built = self
            .workspace
            .built
            .bodies
            .get(&body)
            .ok_or(NotFixed::Missing)?;
        fix(self.workspace.document(), body, built)
    }

    fn not_fixed(&mut self, why: &NotFixed) {
        self.notices.push(match why {
            NotFixed::Used(step) => self.tr.tr_args("fix-used", &[("step", &step.to_string())]),
            NotFixed::Missing | NotFixed::Unstorable => self.tr.tr("fix-failed"),
        });
    }

    /// Asks before the history of `body` is given up.
    pub(crate) fn ask_to_fix(&mut self, body: Option<StepId>) {
        if self.refuse_read_only() || self.feature.is_some() {
            return;
        }
        let Some(body) = body.or_else(|| self.one_body()) else {
            return;
        };
        match self.fixed(body) {
            Ok(after) => {
                let steps = self.workspace.document().steps.len() + 1 - after.steps.len();
                self.fixing.ask = Some((body, steps));
                self.fixing.offer = None;
            }
            Err(why) => self.not_fixed(&why),
        }
    }

    fn fix_body(&mut self, body: StepId) {
        // The file as it was stays beside the new one.
        let mut kept = None;
        if let Some(path) = self.workspace.path.clone().filter(|p| p.exists()) {
            let copy = path.with_extension("before-fix.shapeit");
            match std::fs::copy(&path, &copy) {
                Ok(_) => kept = copy.file_name().map(|n| n.to_string_lossy().into_owned()),
                Err(e) => {
                    self.notices
                        .push(format!("{} {e}", self.tr.tr("fix-failed")));
                    return;
                }
            }
        }
        match self.fixed(body) {
            Ok(after) => {
                let label = self.tr.tr("cmd-fix-body");
                self.workspace.change(&label, |d| *d = after);
                self.workspace.parts.clear();
                if let Some(name) = kept {
                    self.notices
                        .push(self.tr.tr_args("fix-kept", &[("name", &name)]));
                }
            }
            Err(why) => self.not_fixed(&why),
        }
    }

    pub(crate) fn fix_dialog(&mut self, ctx: &egui::Context) {
        let Some((body, steps)) = self.fixing.ask else {
            return;
        };
        let name = self.object_name(body);
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("fix-body")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(self.tr.tr("cmd-fix-body"));
            ui.label(self.tr.tr_args("fix-text", &[("name", &name)]));
            ui.label(self.tr.tr_count("fix-steps", "count", steps as f64));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.tr.tr("fix-do")).clicked() {
                    answer = Some(true);
                }
                if ui.button(self.tr.tr("unsaved-cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            self.fixing.ask = None;
            if yes {
                self.fix_body(body);
            }
        }
    }

    /// The offer to fix a body whose steps take long, after a rebuild.
    pub(crate) fn offer_to_fix(&mut self) {
        let limit = self.settings.fix_after_seconds;
        if limit == 0 {
            self.fixing.offer = None;
            return;
        }
        let document = self.workspace.document();
        let mut spent = std::collections::BTreeMap::<StepId, (Duration, usize)>::new();
        for state in &self.workspace.built.states {
            let Some(step) = document.step(state.step) else {
                continue;
            };
            let (made, changed, _) = effect(&step.operation, step.id);
            for body in made.into_iter().chain(changed) {
                let entry = spent.entry(body).or_default();
                entry.0 += state.time;
                entry.1 += 1;
            }
        }
        let slowest = spent
            .into_iter()
            .filter(|(body, (time, steps))| {
                *steps > 1
                    && *time > Duration::from_secs(u64::from(limit))
                    && self.workspace.built.bodies.contains_key(body)
                    && !self.fixing.offered.contains(body)
            })
            .max_by_key(|(_, (time, _))| *time);
        if let Some((body, _)) = slowest
            && self.fixed(body).is_ok()
        {
            self.fixing.offered.insert(body);
            self.fixing.offer = Some(body);
        }
    }
}
