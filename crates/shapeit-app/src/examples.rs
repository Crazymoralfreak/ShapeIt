//! Examples shipped with ShapeIt (plan Д-1): `.shapeit` files in the
//! `examples` package of `assets/`, listed in its `examples.json` with a
//! title, a line about each, and the volume of its bodies. CI opens every
//! example, rebuilds it and checks that volume, so an example never breaks
//! unnoticed; an example of an older schema migrates like any file.
//!
//! An example opens as a new, unsaved document: saving it asks where, so
//! the original in `assets/` never changes.

use std::io::Cursor;

use serde::{Deserialize, Serialize};
use shapeit_assets::{AssetError, Assets};
use shapeit_document::{Document, FileError, file};
use shapeit_i18n::Language;

/// The asset package of the examples.
pub const PACKAGE: &str = "examples";
/// Its index.
pub const INDEX: &str = "examples.json";

/// A text in each language of the interface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Example {
    /// File name inside the package.
    pub file: String,
    pub title: Text,
    pub about: Text,
    /// Total volume of the bodies in mm³: the reference CI checks.
    pub volume: f64,
}

/// The examples of this copy of ShapeIt.
pub struct Examples {
    assets: Assets,
    pub list: Vec<Example>,
}

impl Examples {
    /// The examples of the assets folder `root`.
    pub fn open(root: &std::path::Path) -> Result<Self, AssetError> {
        let assets = Assets::open(root)?;
        let index = assets.read(PACKAGE, INDEX)?;
        let list = serde_json::from_slice(&index)
            .map_err(|e| AssetError::BadCatalog(format!("{INDEX}: {e}")))?;
        Ok(Self { assets, list })
    }

    /// The document of `example`.
    pub fn document(&self, example: &Example) -> Result<Document, FileError> {
        let bytes = self
            .assets
            .read(PACKAGE, &example.file)
            .map_err(|e| FileError::Corrupt(e.to_string()))?;
        file::from_reader(Cursor::new(bytes))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::collections::BTreeMap;

    use shapeit_core::{Boolean, Primitive};
    use shapeit_document::{Model, Operation, StepId};

    use super::*;

    /// Test programs run from deep inside `target/`: the assets of the
    /// source tree.
    fn workspace_assets() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")
    }

    fn rebuild(document: &Document) -> (Model, f64) {
        let mut model = Model::new();
        model.rebuild_all(document);
        let volume = model
            .bodies()
            .values()
            .map(|b| b.mass_properties(0.01).volume)
            .sum();
        (model, volume)
    }

    /// Every example opens, rebuilds without a failed step and has the
    /// volume its index says.
    #[test]
    fn every_example_rebuilds_to_its_reference_volume() {
        let examples = Examples::open(&workspace_assets()).unwrap();
        assert!(examples.list.len() >= 4);
        for example in &examples.list {
            let document = examples.document(example).unwrap();
            let (model, volume) = rebuild(&document);
            assert!(
                model.errors().is_empty(),
                "{}: {:?}",
                example.file,
                model.errors()
            );
            let error = (volume - example.volume).abs() / example.volume;
            assert!(
                error < 0.005,
                "{}: volume {volume} vs {}",
                example.file,
                example.volume
            );
            assert!(!example.title.ru.is_empty() && !example.about.en.is_empty());
        }
    }

    // The examples, as code. `cargo test -p shapeit-app write_examples --
    // --ignored` writes them into assets/examples; then `cargo xtask
    // asset-catalog` records the new files.

    struct Builder {
        document: Document,
    }

    impl Builder {
        fn new() -> Self {
            Self {
                document: Document::new(),
            }
        }

        fn add(&mut self, primitive: Primitive, at: [f64; 3]) -> StepId {
            self.document.push(Operation::Primitive { primitive, at })
        }

        fn boolean(&mut self, operation: Boolean, target: StepId, tools: &[StepId]) {
            self.document.push(Operation::Boolean {
                operation,
                target,
                tools: tools.to_vec(),
                keep_tools: false,
            });
        }

        fn rotate(&mut self, body: StepId, about: [f64; 3], axis: [f64; 3], degrees: f64) {
            self.document.push(Operation::Rotate {
                bodies: vec![body],
                about,
                axis,
                degrees,
            });
        }

        fn name(&mut self, body: StepId, name: &str) {
            self.document.look_mut(body).name = name.to_owned();
        }
    }

    fn text(en: &str, ru: &str) -> Text {
        Text {
            en: en.into(),
            ru: ru.into(),
        }
    }

    fn bushing() -> Document {
        let mut b = Builder::new();
        let body = b.add(
            Primitive::Cylinder {
                radius: 12.0,
                height: 20.0,
            },
            [0.0; 3],
        );
        let bore = b.add(
            Primitive::Cylinder {
                radius: 6.0,
                height: 30.0,
            },
            [0.0, 0.0, -5.0],
        );
        let flange = b.add(
            Primitive::Cylinder {
                radius: 18.0,
                height: 4.0,
            },
            [0.0; 3],
        );
        b.boolean(Boolean::Union, body, &[flange]);
        b.boolean(Boolean::Difference, body, &[bore]);
        b.name(body, "Bushing");
        b.document
    }

    fn bracket() -> Document {
        let mut b = Builder::new();
        let base = b.add(
            Primitive::Box {
                size: [60.0, 30.0, 6.0],
            },
            [0.0; 3],
        );
        let wall = b.add(
            Primitive::Box {
                size: [6.0, 30.0, 40.0],
            },
            [0.0; 3],
        );
        b.boolean(Boolean::Union, base, &[wall]);
        let holes: Vec<StepId> = [20.0, 45.0]
            .map(|x| {
                b.add(
                    Primitive::Cylinder {
                        radius: 3.0,
                        height: 20.0,
                    },
                    [x, 15.0, -5.0],
                )
            })
            .to_vec();
        b.boolean(Boolean::Difference, base, &holes);
        // A hole through the wall, along x.
        let through = b.add(
            Primitive::Cylinder {
                radius: 4.0,
                height: 20.0,
            },
            [-5.0, 15.0, 26.0],
        );
        b.rotate(through, [-5.0, 15.0, 26.0], [0.0, 1.0, 0.0], 90.0);
        b.boolean(Boolean::Difference, base, &[through]);
        b.name(base, "Bracket");
        b.document
    }

    fn die() -> Document {
        let mut b = Builder::new();
        let cube = b.add(Primitive::Box { size: [16.0; 3] }, [0.0; 3]);
        // One pip on top, two on the front, three on the right.
        let mut pips = vec![b.add(Primitive::Sphere { radius: 1.6 }, [8.0, 8.0, 16.0])];
        for (x, z) in [(4.0, 12.0), (12.0, 4.0)] {
            pips.push(b.add(Primitive::Sphere { radius: 1.6 }, [x, 0.0, z]));
        }
        for (y, z) in [(4.0, 12.0), (8.0, 8.0), (12.0, 4.0)] {
            pips.push(b.add(Primitive::Sphere { radius: 1.6 }, [16.0, y, z]));
        }
        b.boolean(Boolean::Difference, cube, &pips);
        b.name(cube, "Die");
        b.document
    }

    fn dumbbell() -> Document {
        let mut b = Builder::new();
        let bar = b.add(
            Primitive::Cylinder {
                radius: 3.0,
                height: 60.0,
            },
            [0.0, 0.0, -30.0],
        );
        b.rotate(bar, [0.0; 3], [0.0, 1.0, 0.0], 90.0);
        let left = b.add(Primitive::Sphere { radius: 9.0 }, [-30.0, 0.0, 0.0]);
        let right = b.add(Primitive::Sphere { radius: 9.0 }, [30.0, 0.0, 0.0]);
        b.boolean(Boolean::Union, bar, &[left, right]);
        b.name(bar, "Dumbbell");
        b.document
    }

    #[test]
    #[ignore]
    fn write_examples() {
        let root = workspace_assets().join(PACKAGE);
        std::fs::create_dir_all(&root).unwrap();
        let examples: Vec<(&str, Text, Text, Document)> = vec![
            (
                "bushing.shapeit",
                text("Flanged bushing", "Втулка с фланцем"),
                text(
                    "Cylinders joined and bored: union and difference.",
                    "Цилиндры, объединение и расточка: сложение и вычитание тел.",
                ),
                bushing(),
            ),
            (
                "bracket.shapeit",
                text("Angle bracket", "Уголковый кронштейн"),
                text(
                    "Two plates and three holes, one of them turned to go through the wall.",
                    "Две пластины и три отверстия, одно повёрнуто сквозь стенку.",
                ),
                bracket(),
            ),
            (
                "die.shapeit",
                text("Game die", "Игральный кубик"),
                text(
                    "Spherical pips cut into a cube: curved faces crossing flat ones.",
                    "Сферические лунки в кубе: кривые поверхности пересекают плоские.",
                ),
                die(),
            ),
            (
                "dumbbell.shapeit",
                text("Dumbbell", "Гантель"),
                text(
                    "A bar turned on its side and two balls joined to it.",
                    "Стержень, повёрнутый набок, и два шара на его концах.",
                ),
                dumbbell(),
            ),
        ];
        let mut index = Vec::new();
        let mut seen = BTreeMap::new();
        for (file, title, about, document) in examples {
            let (model, volume) = rebuild(&document);
            assert!(model.errors().is_empty(), "{file}: {:?}", model.errors());
            seen.insert(file, volume);
            std::fs::write(root.join(file), file::to_bytes(&document).unwrap()).unwrap();
            index.push(Example {
                file: file.into(),
                title,
                about,
                volume: (volume * 1000.0).round() / 1000.0,
            });
        }
        let json = serde_json::to_string_pretty(&index).unwrap();
        std::fs::write(root.join(INDEX), json + "\n").unwrap();
        println!("{seen:?}");
    }
}
