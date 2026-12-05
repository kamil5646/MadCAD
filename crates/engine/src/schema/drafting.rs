//! Contracts and result types for the commands in `cmd/drafting.rs` (MadCAD 2D drawings).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Turn a blank design into a 2D drawing: one sketch on the XY plane, opened for editing, that
/// the design keeps open as its drawing sheet.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingStartParams {
    /// The drawing sketch's name. Default: `Drawing`.
    #[serde(default)]
    pub name: Option<String>,
}

/// Open the 2D drawing's sketch for editing (it is made again on XY when it was deleted).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingEditParams {}

/// Make a 2D drawing an ordinary 3D design: its sketch stays, the other tools come back.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingTo3dParams {}

/// What `drafting.start` and `drafting.edit` return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingSketchResult {
    /// The drawing sketch's feature id.
    pub sketch: u64,
    /// True when the call made the sketch (a new drawing, or one whose sketch was deleted).
    pub created: bool,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// What `drafting.to_3d` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingTo3dResult {
    /// False: the design is no longer a 2D drawing.
    pub drafting: bool,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// How a layer's curves are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Linetype {
    /// A solid line.
    #[default]
    Continuous,
    /// Long dashes.
    Dashed,
    /// Long dash, short dash (an axis).
    Dashdot,
    /// Dots.
    Dotted,
}

/// One layer of a 2D drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DraftingLayer {
    /// Its name, unique in the drawing; layer `0` always exists.
    pub name: String,
    /// Its curves' colour, `#rrggbb`; null: the sketch's own colours (which show how constrained a curve is).
    #[serde(default)]
    pub color: Option<String>,
    /// Its curves' line type (a construction line keeps its own dashes).
    #[serde(default)]
    pub linetype: Linetype,
    /// Its curves' line weight in mm; 0: the default weight.
    #[serde(default)]
    pub weight: f64,
    /// False: its curves are not drawn.
    #[serde(default = "yes")]
    pub visible: bool,
    /// True: its curves can't be picked in the window.
    #[serde(default)]
    pub locked: bool,
}

fn yes() -> bool {
    true
}

impl DraftingLayer {
    /// Layer `0` as a new drawing has it.
    pub fn default_layer() -> Self {
        DraftingLayer { name: "0".into(), color: None, linetype: Linetype::Continuous, weight: 0.0, visible: true, locked: false }
    }

    /// The layer with a colour and weight it can be drawn with (a hostile note's are dropped).
    pub fn sanitized(mut self) -> Self {
        let hex_ok = |c: &String| c.len() == 7 && c.starts_with('#') && c.chars().skip(1).all(|c| c.is_ascii_hexdigit());
        if !self.color.as_ref().is_some_and(hex_ok) {
            self.color = None;
        }
        if !(self.weight.is_finite() && (0.0..=2.0).contains(&self.weight)) {
            self.weight = 0.0;
        }
        self
    }

    /// The colour as RGB, when it has one.
    pub fn rgb(&self) -> Option<[u8; 3]> {
        let hex = self.color.as_deref()?.strip_prefix('#')?;
        let byte = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        Some([byte(0)?, byte(2)?, byte(4)?])
    }
}

/// A layer and how many of the drawing's curves are on it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingLayerInfo {
    #[serde(flatten)]
    pub layer: DraftingLayer,
    /// How many curves are on it.
    pub curves: usize,
}

/// List the 2D drawing's layers.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingLayersParams {}

/// Add a layer to the 2D drawing.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingLayerAddParams {
    /// Its name: 1 to 64 characters, unique, no leading or trailing spaces.
    pub name: String,
    /// Its colour, `#rrggbb`. Default: the sketch's own colours.
    #[serde(default)]
    pub color: Option<String>,
    /// Its line type. Default: continuous.
    #[serde(default)]
    pub linetype: Option<Linetype>,
    /// Its line weight in mm, 0 to 2. Default: 0 (the default weight).
    #[serde(default)]
    pub weight: Option<f64>,
    /// Make it the current layer. Default: false.
    #[serde(default)]
    pub current: Option<bool>,
}

/// Change a layer of the 2D drawing.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingLayerSetParams {
    /// The layer to change.
    pub name: String,
    /// Its new name (layer 0 keeps its name).
    #[serde(default)]
    pub rename: Option<String>,
    /// Its colour, `#rrggbb`, or null for the sketch's own colours. Default: unchanged.
    #[serde(default, deserialize_with = "some_value")]
    pub color: Option<Option<String>>,
    /// Its line type. Default: unchanged.
    #[serde(default)]
    pub linetype: Option<Linetype>,
    /// Its line weight in mm, 0 to 2. Default: unchanged.
    #[serde(default)]
    pub weight: Option<f64>,
    /// Whether its curves are drawn. Default: unchanged.
    #[serde(default)]
    pub visible: Option<bool>,
    /// Whether its curves can be picked. Default: unchanged.
    #[serde(default)]
    pub locked: Option<bool>,
}

/// A key that is present, null included, as `Some` (absent stays `None` through `default`).
fn some_value<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Delete a layer of the 2D drawing; its curves move to another layer.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingLayerRemoveParams {
    /// The layer to delete (not 0).
    pub name: String,
    /// Where its curves go. Default: layer 0.
    #[serde(default)]
    pub to: Option<String>,
}

/// Choose the layer new curves go to.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingLayerCurrentParams {
    /// The layer.
    pub name: String,
}

/// Move curves of the drawing sketch to a layer.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingLayerAssignParams {
    /// The curve ids (`l1`, `c2`…) of the drawing sketch.
    pub curves: Vec<String>,
    /// The layer they go to.
    pub layer: String,
}

/// What the layer commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingLayersResult {
    /// The layers, layer 0 first.
    pub layers: Vec<DraftingLayerInfo>,
    /// The layer new curves go to.
    pub current: String,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// How a hatch fills its area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HatchPattern {
    /// Parallel lines.
    #[default]
    Lines,
    /// Two sets of parallel lines across each other.
    Cross,
}

/// One hatch of a 2D drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DraftingHatch {
    /// Its id (`h1`, `h2`…).
    pub id: String,
    /// A point inside the closed area it fills, in the drawing's coordinates (mm).
    pub at: [f64; 2],
    /// Lines or crossed lines.
    #[serde(default)]
    pub pattern: HatchPattern,
    /// The lines' angle in degrees from the x axis.
    #[serde(default = "default_angle")]
    pub angle: f64,
    /// The distance between lines, in mm.
    #[serde(default = "default_spacing")]
    pub spacing: f64,
    /// The layer it is drawn on.
    #[serde(default = "default_layer_name")]
    pub layer: String,
}

fn default_angle() -> f64 {
    45.0
}

fn default_spacing() -> f64 {
    3.0
}

fn default_layer_name() -> String {
    "0".into()
}

/// Hatch the closed area of the drawing around a point.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingHatchAddParams {
    /// A point inside the area, `[x, y]` in mm.
    pub at: [f64; 2],
    /// Lines or crossed lines. Default: lines.
    #[serde(default)]
    pub pattern: Option<HatchPattern>,
    /// The lines' angle in degrees. Default: 45.
    #[serde(default)]
    pub angle: Option<f64>,
    /// The distance between lines in mm, 0.05 to 10000. Default: 3.
    #[serde(default)]
    pub spacing: Option<f64>,
    /// The layer. Default: the current layer.
    #[serde(default)]
    pub layer: Option<String>,
}

/// Change a hatch of the drawing.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingHatchSetParams {
    /// The hatch.
    pub id: String,
    /// A new point inside the area it fills. Default: unchanged.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// Default: unchanged.
    #[serde(default)]
    pub pattern: Option<HatchPattern>,
    /// Default: unchanged.
    #[serde(default)]
    pub angle: Option<f64>,
    /// Default: unchanged.
    #[serde(default)]
    pub spacing: Option<f64>,
    /// Default: unchanged.
    #[serde(default)]
    pub layer: Option<String>,
}

/// Delete hatches of the drawing.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingHatchRemoveParams {
    /// The hatch ids.
    pub ids: Vec<String>,
}

/// What the hatch commands return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingHatchesResult {
    /// The drawing's hatches.
    pub hatches: Vec<DraftingHatch>,
    /// The hatch the call made (`drafting.hatch.add`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// Change the drawing's settings.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingSettingsParams {
    /// True: new sketch dimensions measure only (driven) unless given a value. Default: unchanged.
    #[serde(default)]
    pub reference_dimensions: Option<bool>,
}

/// What `drafting.settings` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingSettingsResult {
    /// Whether new dimensions measure only.
    pub reference_dimensions: bool,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// The file a print goes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PrintFormat {
    Pdf,
    Svg,
}

/// The paper a drawing is printed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PrintPaper {
    #[serde(alias = "A4")]
    A4,
    #[serde(alias = "A3")]
    A3,
    #[serde(alias = "A2")]
    A2,
    #[serde(alias = "A1")]
    A1,
    #[serde(alias = "A0")]
    A0,
}

/// Which way the paper lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PrintOrientation {
    Landscape,
    Portrait,
}

/// The title block's field names (in the language the sheet is printed in).
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PrintLabels {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub scale: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub sheet: Option<String>,
}

/// Print the 2D drawing on one sheet with a border and a title block.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingExportParams {
    /// The file to write (.pdf or .svg). Without it an SVG comes back as text; a PDF needs it.
    #[serde(default)]
    pub path: Option<String>,
    /// Default: from the path's extension, else pdf.
    #[serde(default)]
    pub format: Option<PrintFormat>,
    /// Default: a4.
    #[serde(default)]
    pub paper: Option<PrintPaper>,
    /// Default: landscape.
    #[serde(default)]
    pub orientation: Option<PrintOrientation>,
    /// N of the scale 1:N (10 is 1:10, 0.5 is 2:1). Default: the largest standard scale the drawing fits at.
    #[serde(default)]
    pub scale: Option<f64>,
    /// Everything in black. Default: false (layers print in their colours).
    #[serde(default)]
    pub monochrome: Option<bool>,
    /// The title block's title. Default: the design's name.
    #[serde(default)]
    pub title: Option<String>,
    /// Default: the design's author or organization.
    #[serde(default)]
    pub author: Option<String>,
    /// Default: today.
    #[serde(default)]
    pub date: Option<String>,
    /// The title block's field names. Default: English.
    #[serde(default)]
    pub labels: Option<PrintLabels>,
}

/// What `drafting.export` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingExportResult {
    /// The file written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub format: PrintFormat,
    /// The paper, A4 to A0.
    pub paper: String,
    /// The scale printed, `1:10` or `2:1`.
    pub scale: String,
    pub width_mm: f64,
    pub height_mm: f64,
    /// False when the drawing at this scale is bigger than the drawing area.
    pub fits: bool,
    /// The SVG, when no path was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svg: Option<String>,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// Write the 2D drawing as DXF at full size, on its layers.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingExportDxfParams {
    /// The .dxf file to write. Without it the DXF comes back as text.
    #[serde(default)]
    pub path: Option<String>,
}

/// What `drafting.export_dxf` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DraftingExportDxfResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// How many layers the file has (the drawing's and DIMENSIONS).
    pub layers: usize,
    /// How many entities it has.
    pub entities: usize,
    /// The DXF, when no path was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxf: Option<String>,
    /// In the warn parameter-check mode: what the call's parameters got wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub param_warnings: Vec<String>,
}

/// Import an ASCII DXF into the drawing, each DXF layer onto a drawing layer.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DraftingImportDxfParams {
    /// The DXF file. Give it or `text`.
    #[serde(default)]
    pub path: Option<String>,
    /// The DXF itself.
    #[serde(default)]
    pub text: Option<String>,
    /// A factor the drawing is scaled by. Default: 1.
    #[serde(default)]
    pub scale: Option<f64>,
    /// The width it is scaled to, in mm (wins over `scale`).
    #[serde(default)]
    pub width: Option<f64>,
    /// The height it is scaled to, in mm (wins over `scale`).
    #[serde(default)]
    pub height: Option<f64>,
    /// Degrees it is turned by. Default: 0.
    #[serde(default)]
    pub angle: Option<f64>,
    /// What lands on `at`: the file's origin or the drawing's centre. Default: origin.
    #[serde(default)]
    pub align: Option<String>,
    /// Where it goes, `[x, y]` in mm. Default: the origin.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// Snapping tolerance in mm. Default: 0.0001.
    #[serde(default)]
    pub tolerance: Option<f64>,
}

#[cfg(test)]
#[path = "drafting_tests.rs"]
mod tests;
