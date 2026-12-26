//! Lessons inside ShapeIt (plan Д-2). A lesson is a file of the `lessons`
//! asset package: steps, each with a text in every language of the
//! interface, the command whose menu item to light up, and what finishes
//! it: a step of the document, a value of one, the bodies, or something
//! done in the window (the camera turned, a view chosen). Each step also
//! carries a solution, the commands that pass it: CI runs every lesson by
//! its solutions, so a lesson nobody can pass breaks the build.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shapeit_assets::{AssetError, Assets};
use shapeit_document::{Document, Model};
use shapeit_i18n::Language;

/// The asset package of the lessons.
pub const PACKAGE: &str = "lessons";
/// Its index: the lesson files in order.
pub const INDEX: &str = "lessons.json";

/// A text in each language of the interface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub en: String,
    pub ru: String,
}

impl Text {
    pub fn get(&self, language: Language) -> &str {
        match language {
            Language::English => &self.en,
            Language::Russian => &self.ru,
        }
    }
}

/// What finishes a step. Steps and values count only what was added
/// after the lesson began.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Done {
    /// At least `count` steps of the operation `op` (as in the file:
    /// `sketch`, `extrude`, `fillet`…).
    Step {
        op: String,
        #[serde(default = "one")]
        count: usize,
    },
    /// The newest step of `op` has a number at `pointer` (a JSON pointer
    /// into the step as saved) between `min` and `max`.
    Value {
        op: String,
        pointer: String,
        min: f64,
        max: f64,
    },
    /// The newest step of `op` has a list at `pointer` with at least
    /// `min` items.
    Count {
        op: String,
        pointer: String,
        min: usize,
    },
    /// The volume of all bodies, in mm³, between `min` and `max`.
    Volume { min: f64, max: f64 },
    /// Something done in the window: `orbit`, `zoom`, `pan`, `view`.
    Event { name: String },
    /// Variable `name` has a value between `min` and `max`.
    Variable { name: String, min: f64, max: f64 },
    /// A step of `op` added in the lesson follows a variable.
    Follows { op: String },
    /// The document has at least `min` design variants.
    Variants { min: usize },
    /// The drawing's title block names the part.
    Drawing {},
    /// All of these.
    All { of: Vec<Done> },
}

fn one() -> usize {
    1
}

/// One way to pass a step: a command of the document, or something done
/// in the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Move {
    Command { command: String, args: Value },
    Event { event: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub text: Text,
    /// The command (as `model.extrude`) whose menu item lights up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    pub done: Done,
    pub solution: Vec<Move>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lesson {
    pub id: String,
    pub title: Text,
    pub about: Text,
    pub steps: Vec<Step>,
}

/// What a step is checked against.
pub struct Facts<'a> {
    pub document: &'a Document,
    /// Steps of the document before the lesson began.
    pub before: usize,
    /// Volume of the bodies now, mm³.
    pub volume: f64,
    /// What was done in the window since the step began.
    pub events: &'a [String],
}

impl Done {
    pub fn met(&self, facts: &Facts) -> bool {
        let added = || {
            facts
                .document
                .steps
                .iter()
                .skip(facts.before)
                .filter(|s| !s.suppressed)
        };
        let op_of = |s: &&shapeit_document::Step| -> Option<Value> {
            serde_json::to_value(&s.operation).ok()
        };
        match self {
            Done::Step { op, count } => {
                added()
                    .filter(|s| op_of(s).is_some_and(|v| v["op"] == op.as_str()))
                    .count()
                    >= *count
            }
            Done::Value {
                op,
                pointer,
                min,
                max,
            } => added()
                .filter_map(|s| op_of(&s))
                .rfind(|v| v["op"] == op.as_str())
                .and_then(|v| v.pointer(pointer).and_then(Value::as_f64))
                .is_some_and(|x| (*min..=*max).contains(&x)),
            Done::Count { op, pointer, min } => added()
                .filter_map(|s| op_of(&s))
                .rfind(|v| v["op"] == op.as_str())
                .and_then(|v| v.pointer(pointer).and_then(Value::as_array).map(Vec::len))
                .is_some_and(|n| n >= *min),
            Done::Volume { min, max } => (*min..=*max).contains(&facts.volume),
            Done::Event { name } => facts.events.iter().any(|e| e == name),
            Done::Variable { name, min, max } => {
                shapeit_document::variables::values(facts.document)
                    .0
                    .get(name)
                    .is_some_and(|x| (*min..=*max).contains(x))
            }
            Done::Follows { op } => added()
                .filter(|s| op_of(s).is_some_and(|v| v["op"] == op.as_str()))
                .any(|s| s.source.is_some()),
            Done::Variants { min } => facts.document.variants.len() >= *min,
            Done::Drawing {} => facts
                .document
                .drawing
                .as_ref()
                .is_some_and(|d| !d.title.name.trim().is_empty()),
            Done::All { of } => of.iter().all(|d| d.met(facts)),
        }
    }
}

/// Total volume of the bodies of a built model, mm³.
pub fn volume(model: &Model) -> f64 {
    model
        .bodies()
        .values()
        .map(|b| b.mass_properties(0.01).volume)
        .sum()
}

#[derive(Debug)]
pub enum LessonError {
    Asset(AssetError),
    Bad(String),
}

impl std::fmt::Display for LessonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LessonError::Asset(e) => write!(f, "{e}"),
            LessonError::Bad(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LessonError {}

/// The lessons of the assets folder `root`, in order.
pub fn load(root: &std::path::Path) -> Result<Vec<Lesson>, LessonError> {
    let assets = Assets::open(root).map_err(LessonError::Asset)?;
    let index = assets.read(PACKAGE, INDEX).map_err(LessonError::Asset)?;
    let files: Vec<String> =
        serde_json::from_slice(&index).map_err(|e| LessonError::Bad(format!("{INDEX}: {e}")))?;
    files
        .iter()
        .map(|file| {
            let bytes = assets.read(PACKAGE, file).map_err(LessonError::Asset)?;
            serde_json::from_slice(&bytes).map_err(|e| LessonError::Bad(format!("{file}: {e}")))
        })
        .collect()
}

/// Runs a command of a lesson's solution: a step, or a change of the
/// variables or the variants.
pub fn run(
    document: &mut Document,
    command: &str,
    args: &Value,
) -> Result<(), shapeit_document::commands::CommandError> {
    if shapeit_document::variables::is_variable_command(command) {
        shapeit_document::variables::change(document, command, args)?;
    } else if shapeit_document::variants::is_variant_command(command) {
        shapeit_document::variants::change(document, command, args)?;
    } else if command == "drawing.title" {
        // Typed into the sheet's card; not a step of the history.
        let mut spec = document.drawing.clone().unwrap_or_default();
        spec.title.name = args["name"].as_str().unwrap_or_default().to_owned();
        document.drawing = Some(spec);
    } else {
        let c = shapeit_document::commands::command(document, command, args)?;
        shapeit_document::commands::apply(document, c);
    }
    Ok(())
}

/// Passes `lesson` by its solutions on an empty document; the error names
/// the first step that is already done before its solution, or not done
/// after it.
pub fn rehearse(lesson: &Lesson) -> Result<(), String> {
    let mut document = Document::new();
    for (n, step) in lesson.steps.iter().enumerate() {
        let name = format!("{} step {}", lesson.id, n + 1);
        let mut events = Vec::new();
        let check = |document: &Document, events: &[String]| {
            let mut model = Model::new();
            model.rebuild_all(document);
            if let Some((id, e)) = model.errors().first() {
                return Err(format!("{name}: step {id:?} fails: {e:?}"));
            }
            Ok(step.done.met(&Facts {
                document,
                before: 0,
                volume: volume(&model),
                events,
            }))
        };
        if check(&document, &events)? {
            return Err(format!("{name} is done before anything is done"));
        }
        for m in &step.solution {
            match m {
                Move::Command { command, args } => {
                    run(&mut document, command, args)
                        .map_err(|e| format!("{name}: {command}: {e:?}"))?;
                }
                Move::Event { event } => events.push(event.clone()),
            }
        }
        if !check(&document, &events)? {
            return Err(format!("{name} is not done by its solution"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    fn lessons() -> Vec<Lesson> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        load(&root).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    #[allow(clippy::panic)]
    fn every_lesson_can_be_passed() {
        let all = lessons();
        assert!(all.len() >= 2);
        for lesson in &all {
            assert!(!lesson.steps.is_empty(), "{}", lesson.id);
            for step in &lesson.steps {
                assert!(!step.text.en.is_empty() && !step.text.ru.is_empty());
            }
            rehearse(lesson).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    #[test]
    #[allow(clippy::panic)]
    fn highlights_name_real_commands() {
        for lesson in lessons() {
            for step in &lesson.steps {
                if let Some(h) = &step.highlight {
                    assert!(
                        shapeit_commands::COMMANDS
                            .iter()
                            .any(|c| c.id.name() == h.as_str()),
                        "{}: {h}",
                        lesson.id
                    );
                }
            }
        }
    }
}
