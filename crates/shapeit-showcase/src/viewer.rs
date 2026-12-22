//! The model in one HTML file (plan Д-14): the bodies as binary glTF,
//! compressed, inside a viewer on WebGL2 that turns, measures edges and
//! distances, cuts and pulls the parts apart. The file opens offline,
//! makes no requests and holds no code but ShapeIt's own.

use base64::Engine;
use serde::Serialize;

use crate::ShownBody;

/// The words of the viewer, in the interface language.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Text {
    pub title: String,
    pub subtitle: String,
    pub parts: String,
    pub show_all: String,
    pub fit: String,
    pub views: String,
    pub iso: String,
    pub top: String,
    pub front: String,
    pub right: String,
    pub measure: String,
    pub measure_hint: String,
    pub pick_second: String,
    pub edge_length: String,
    pub distance: String,
    pub section: String,
    pub axis: String,
    pub cut: String,
    pub explode: String,
    pub ar: String,
    pub unsupported: String,
    pub loading: String,
    pub view_label: String,
    pub tools_label: String,
    pub g: String,
    pub kg: String,
    /// Annotations of the model (PMI): a point, mm, and what stands there.
    pub notes: Vec<Label>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Label {
    pub at: [f64; 3],
    pub text: String,
}

impl Default for Text {
    /// The words in English, for files made without a window.
    fn default() -> Self {
        let s = |t: &str| t.to_string();
        Text {
            title: s("ShapeIt model"),
            subtitle: String::new(),
            parts: s("Parts"),
            show_all: s("Show all"),
            fit: s("Fit"),
            views: s("View"),
            iso: s("Isometric"),
            top: s("Top"),
            front: s("Front"),
            right: s("Right"),
            measure: s("Measure"),
            measure_hint: s("Click an edge for its length, or two points for the distance"),
            pick_second: s("Click the second point"),
            edge_length: s("Edge length"),
            distance: s("Distance"),
            section: s("Section"),
            axis: s("Axis"),
            cut: s("Position"),
            explode: s("Explode"),
            ar: s("View in AR"),
            unsupported: s("This browser cannot show the model: it needs WebGL 2"),
            loading: s("Loading the model…"),
            view_label: s("The model, turned by dragging"),
            tools_label: s("Viewer tools"),
            g: s("g"),
            kg: s("kg"),
            notes: Vec::new(),
        }
    }
}

/// How lengths are shown: the document's units.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Units {
    /// "мм", "in".
    pub name: String,
    /// Millimetres in one unit.
    pub per_unit: f64,
    pub decimals: usize,
    /// A decimal comma.
    pub comma: bool,
}

/// The AR files put beside the HTML file, by their names there.
#[derive(Clone, Debug, Serialize)]
pub struct Ar {
    pub usdz: String,
    pub glb: String,
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// JSON safe inside a `<script>`: no `</script>` can end it early.
fn script_json(value: &impl Serialize) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "null".into())
        .replace('<', "\\u003c")
}

/// The viewer of `bodies` as one HTML file.
pub fn html(
    bodies: &[ShownBody],
    text: &Text,
    units: &Units,
    lang: &str,
    ar: Option<&Ar>,
) -> String {
    let glb = crate::glb::write(bodies, true);
    let packed = miniz_oxide::deflate::compress_to_vec(&glb, 9);
    let data = base64::engine::general_purpose::STANDARD.encode(packed);
    include_str!("viewer.html")
        .replace("{{LANG}}", &escape(lang))
        .replace("{{TITLE}}", &escape(&text.title))
        .replace("{{VIEW_LABEL}}", &escape(&text.view_label))
        .replace("{{TOOLS_LABEL}}", &escape(&text.tools_label))
        .replace("{{LOADING}}", &escape(&text.loading))
        .replace("{{TEXT}}", &script_json(text))
        .replace("{{UNITS}}", &script_json(units))
        .replace("{{AR}}", &ar.map_or_else(|| "null".into(), script_json))
        .replace("{{DATA}}", &data)
}

/// The glTF inside a viewer made by [`html`], for tests and checks.
pub fn embedded_glb(html: &str) -> Result<Vec<u8>, String> {
    let start =
        html.find("const DATA = \"").ok_or("no model in the file")? + "const DATA = \"".len();
    let end = html[start..].find('"').ok_or("the model is cut short")? + start;
    let packed = base64::engine::general_purpose::STANDARD
        .decode(&html[start..end])
        .map_err(|e| e.to_string())?;
    miniz_oxide::inflate::decompress_to_vec(&packed).map_err(|e| format!("{e:?}"))
}
