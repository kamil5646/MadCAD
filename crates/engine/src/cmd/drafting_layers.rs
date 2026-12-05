//! Layers of a MadCAD 2D drawing (`drafting`): named groups of the drawing sketch's curves with a
//! colour, a line type and a line weight, which can be hidden or locked.
//!
//! They are kept in the drawing's note in the design's metadata, beside `sketch`:
//! `layers` (the layers after `0`, in order), `current` (where new curves go) and `members`
//! (layer name → curve ids). Layer `0` always exists and holds every curve no layer names, so a
//! drawing without layers stores nothing. Curves a command makes go to the current layer, except
//! that the pieces of a curve a command replaced (Trim, Break, Split) keep that curve's layer.
//! Metadata is kept as it is everywhere, so the design format does not change; a note is limited
//! to 64 KiB, which bounds how many curves can sit on layers other than `0`.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value, json};
use solidcraft_doc::Document;

use super::CommandSpec;
use super::drafting::{drafting_sketch, entry_map, is_drafting, write_drafting};
use crate::params::bad;
use crate::schema::drafting::{
    DraftingImportDxfParams, DraftingLayer, DraftingLayerAddParams, DraftingLayerAssignParams, DraftingLayerCurrentParams, DraftingLayerRemoveParams,
    DraftingLayerSetParams, DraftingLayersParams, DraftingLayersResult,
};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

/// The layer every drawing has, which holds every curve no other layer names.
pub const DEFAULT_LAYER: &str = "0";
/// The most layers a drawing takes.
pub const MAX_LAYERS: usize = 256;
/// The longest layer name.
pub const MAX_NAME: usize = 64;
/// The heaviest line weight, in mm.
pub const MAX_WEIGHT: f64 = 2.0;

const LIST_CONTRACT: TypedContract<DraftingLayersParams> = TypedContract::new();
const ADD_CONTRACT: TypedContract<DraftingLayerAddParams> = TypedContract::new();
const SET_CONTRACT: TypedContract<DraftingLayerSetParams> = TypedContract::new();
const REMOVE_CONTRACT: TypedContract<DraftingLayerRemoveParams> = TypedContract::new();
const CURRENT_CONTRACT: TypedContract<DraftingLayerCurrentParams> = TypedContract::new();
const ASSIGN_CONTRACT: TypedContract<DraftingLayerAssignParams> = TypedContract::new();
const IMPORT_CONTRACT: TypedContract<DraftingImportDxfParams> = TypedContract::new();

fn drafting_enabled(s: &Session) -> std::result::Result<(), String> {
    if is_drafting(&s.doc) { Ok(()) } else { Err("the design is not a 2D drawing".into()) }
}

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("drafting.layers", "Layers", crate::checked!("drafting.layers", list))
        .icon("list")
        .noundo()
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&LIST_CONTRACT)
        .output(output_schema_for::<DraftingLayersResult>)
        .params("→ layers: [{name, color, linetype, weight, visible, locked, curves}], current"),
    CommandSpec::new("drafting.layer.add", "New Layer", crate::checked!("drafting.layer.add", add))
        .icon("list")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&ADD_CONTRACT)
        .output(output_schema_for::<DraftingLayersResult>)
        .params("name (unique, at most 64 characters), color?: \"#rrggbb\", linetype?: continuous|dashed|dashdot|dotted, weight?: mm (0 = default, at most 2), current?: bool (make it the current layer) → layers, current"),
    CommandSpec::new("drafting.layer.set", "Change Layer", crate::checked!("drafting.layer.set", set))
        .icon("list")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&SET_CONTRACT)
        .output(output_schema_for::<DraftingLayersResult>)
        .params("name; any of rename?, color?: \"#rrggbb\" | null (the sketch's own colours), linetype?, weight?, visible?, locked? (layer 0 can't be renamed) → layers, current"),
    CommandSpec::new("drafting.layer.remove", "Delete Layer", crate::checked!("drafting.layer.remove", remove))
        .icon("delete")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&REMOVE_CONTRACT)
        .output(output_schema_for::<DraftingLayersResult>)
        .params("name (not 0); its curves move to `to` (default 0); the current layer becomes 0 when it goes → layers, current"),
    CommandSpec::new("drafting.layer.current", "Set Current Layer", crate::checked!("drafting.layer.current", current))
        .icon("list")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&CURRENT_CONTRACT)
        .output(output_schema_for::<DraftingLayersResult>)
        .params("name: the layer new curves go to → layers, current"),
    CommandSpec::new("drafting.import_dxf", "Import DXF with Layers", crate::checked!("drafting.import_dxf", import_dxf))
        .icon("sketch_dxf")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&IMPORT_CONTRACT)
        .params("path or text: an ASCII DXF; scale?, width?, height?, angle?, align?: origin|center, at? as Insert DXF places it. Each DXF layer becomes a drawing layer (colour and line type from the file; one that is off comes in hidden) and its geometry goes onto it; one undo step → curves, layers_created, by_layer"),
    CommandSpec::new("drafting.layer.assign", "Move to Layer", crate::checked!("drafting.layer.assign", assign))
        .icon("list")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&ASSIGN_CONTRACT)
        .output(output_schema_for::<DraftingLayersResult>)
        .params("curves: [curve ids of the drawing sketch], layer → layers, current"),
];

/// The drawing's layers as saved: layer `0` first (with its saved look, or the default one),
/// then the others in order. Malformed entries are skipped, never fatal.
pub fn layers(doc: &Document) -> Vec<DraftingLayer> {
    let entry = entry_map(doc);
    let mut out = vec![DraftingLayer::default_layer()];
    let mut seen: HashSet<String> = HashSet::from([DEFAULT_LAYER.to_string()]);
    for v in entry.get("layers").and_then(Value::as_array).into_iter().flatten().take(MAX_LAYERS) {
        let Ok(layer) = serde_json::from_value::<DraftingLayer>(v.clone()) else { continue };
        if !valid_name(&layer.name) {
            continue;
        }
        if layer.name == DEFAULT_LAYER {
            out[0] = DraftingLayer { name: DEFAULT_LAYER.into(), ..layer };
        } else if seen.insert(layer.name.clone()) {
            out.push(layer.sanitized());
        }
    }
    out
}

/// The layer new curves go to (layer `0` when the saved one is gone).
pub fn current_layer(doc: &Document) -> String {
    let name = entry_map(doc).get("current").and_then(Value::as_str).unwrap_or(DEFAULT_LAYER).to_string();
    if layers(doc).iter().any(|l| l.name == name) { name } else { DEFAULT_LAYER.into() }
}

/// Curve id → layer name, for the curves on layers other than `0` (layers that no longer exist
/// are left out: their curves are on `0`).
pub fn curve_layers(doc: &Document) -> HashMap<String, String> {
    let names: HashSet<String> = layers(doc).into_iter().map(|l| l.name).collect();
    let mut out = HashMap::new();
    if let Some(members) = entry_map(doc).get("members").and_then(Value::as_object) {
        for (layer, ids) in members {
            if layer == DEFAULT_LAYER || !names.contains(layer) {
                continue;
            }
            for id in ids.as_array().into_iter().flatten().filter_map(Value::as_str) {
                out.insert(id.to_string(), layer.clone());
            }
        }
    }
    out
}

fn valid_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n == name && name.chars().count() <= MAX_NAME && !name.chars().any(char::is_control)
}

fn check_name(cmd: &str, name: &str) -> Result<()> {
    if valid_name(name) { Ok(()) } else { Err(bad(cmd, format!("a layer name is 1 to {MAX_NAME} characters with no leading or trailing spaces"))) }
}

fn check_color(cmd: &str, color: &str) -> Result<()> {
    let hex = color.strip_prefix('#').unwrap_or("");
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) { Ok(()) } else { Err(bad(cmd, "`color` must be #rrggbb")) }
}

fn check_weight(cmd: &str, weight: f64) -> Result<()> {
    if weight.is_finite() && (0.0..=MAX_WEIGHT).contains(&weight) { Ok(()) } else { Err(bad(cmd, format!("`weight` is 0 to {MAX_WEIGHT} mm"))) }
}

/// The curve ids of the drawing sketch.
fn sketch_curves(s: &Session) -> HashSet<String> {
    let Some(id) = drafting_sketch(&s.doc) else { return HashSet::new() };
    super::sketch_store::read(&s.doc, id).map(|sk| sk.curves.iter().map(|c| c.id.clone()).collect()).unwrap_or_default()
}

/// Write `layers`, `current` and `members` into the note: members of curves the sketch no longer
/// has, and of layer `0`, are dropped, and each layer's ids are sorted.
fn save(s: &mut Session, cmd: &str, layers: &[DraftingLayer], current: &str, members: &HashMap<String, String>) -> Result<()> {
    let alive = sketch_curves(s);
    let mut grouped: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (curve, layer) in members {
        if layer != DEFAULT_LAYER && alive.contains(curve) && layers.iter().any(|l| &l.name == layer) {
            grouped.entry(layer.as_str()).or_default().push(curve.as_str());
        }
    }
    for ids in grouped.values_mut() {
        ids.sort_unstable();
    }
    let mut entry = entry_map(&s.doc);
    let default_changed = layers.first().is_some_and(|l| *l != DraftingLayer::default_layer());
    let saved: Vec<&DraftingLayer> = layers.iter().filter(|l| l.name != DEFAULT_LAYER || default_changed).collect();
    set_or_remove(&mut entry, "layers", (!saved.is_empty()).then(|| json!(saved)));
    set_or_remove(&mut entry, "current", (current != DEFAULT_LAYER).then(|| json!(current)));
    set_or_remove(&mut entry, "members", (!grouped.is_empty()).then(|| json!(grouped)));
    write_drafting(s, cmd, Some(entry))
}

fn set_or_remove(entry: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    match value {
        Some(v) => {
            entry.insert(key.into(), v);
        }
        None => {
            entry.remove(key);
        }
    }
}

fn reply(s: &Session) -> Result<Value> {
    let members = curve_layers(&s.doc);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let alive = sketch_curves(s);
    for curve in &alive {
        *counts.entry(members.get(curve).map_or(DEFAULT_LAYER, String::as_str)).or_default() += 1;
    }
    let layers = layers(&s.doc)
        .into_iter()
        .map(|l| {
            let n = counts.get(l.name.as_str()).copied().unwrap_or(0);
            crate::schema::drafting::DraftingLayerInfo { layer: l, curves: n }
        })
        .collect();
    serde_json::to_value(DraftingLayersResult { layers, current: current_layer(&s.doc), param_warnings: Vec::new() })
        .map_err(|e| crate::EngineError::Other(e.to_string()))
}

fn parse<T: serde::de::DeserializeOwned>(cmd: &str, p: &Value) -> Result<T> {
    serde_json::from_value(p.clone()).map_err(|e| bad(cmd, e.to_string()))
}

fn list(s: &mut Session, _p: &Value) -> Result<Value> {
    reply(s)
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.layer.add";
    let a: DraftingLayerAddParams = parse(cmd, p)?;
    check_name(cmd, &a.name)?;
    let mut all = layers(&s.doc);
    if all.iter().any(|l| l.name == a.name) {
        return Err(bad(cmd, format!("there is already a layer `{}`", a.name)));
    }
    if all.len() >= MAX_LAYERS {
        return Err(bad(cmd, format!("a drawing has at most {MAX_LAYERS} layers")));
    }
    if let Some(c) = &a.color {
        check_color(cmd, c)?;
    }
    let weight = a.weight.unwrap_or(0.0);
    check_weight(cmd, weight)?;
    all.push(DraftingLayer { name: a.name.clone(), color: a.color, linetype: a.linetype.unwrap_or_default(), weight, visible: true, locked: false });
    let current = if a.current.unwrap_or(false) { a.name } else { current_layer(&s.doc) };
    let members = curve_layers(&s.doc);
    save(s, cmd, &all, &current, &members)?;
    reply(s)
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.layer.set";
    let a: DraftingLayerSetParams = parse(cmd, p)?;
    let mut all = layers(&s.doc);
    let index = all.iter().position(|l| l.name == a.name).ok_or_else(|| bad(cmd, format!("no layer `{}`", a.name)))?;
    let mut current = current_layer(&s.doc);
    let mut members = curve_layers(&s.doc);
    if let Some(Some(c)) = &a.color {
        check_color(cmd, c)?;
    }
    if let Some(w) = a.weight {
        check_weight(cmd, w)?;
    }
    if let Some(new) = &a.rename
        && *new != a.name
    {
        if a.name == DEFAULT_LAYER {
            return Err(bad(cmd, "layer 0 can't be renamed"));
        }
        check_name(cmd, new)?;
        if all.iter().any(|l| &l.name == new) {
            return Err(bad(cmd, format!("there is already a layer `{new}`")));
        }
        for layer in members.values_mut().filter(|l| **l == a.name) {
            layer.clone_from(new);
        }
        if current == a.name {
            current.clone_from(new);
        }
    }
    let Some(layer) = all.get_mut(index) else { return Err(bad(cmd, format!("no layer `{}`", a.name))) };
    if let Some(new) = a.rename {
        layer.name = new;
    }
    if let Some(color) = a.color {
        layer.color = color;
    }
    if let Some(t) = a.linetype {
        layer.linetype = t;
    }
    if let Some(w) = a.weight {
        layer.weight = w;
    }
    if let Some(v) = a.visible {
        layer.visible = v;
    }
    if let Some(l) = a.locked {
        layer.locked = l;
    }
    save(s, cmd, &all, &current, &members)?;
    reply(s)
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.layer.remove";
    let a: DraftingLayerRemoveParams = parse(cmd, p)?;
    if a.name == DEFAULT_LAYER {
        return Err(bad(cmd, "layer 0 can't be deleted"));
    }
    let mut all = layers(&s.doc);
    if !all.iter().any(|l| l.name == a.name) {
        return Err(bad(cmd, format!("no layer `{}`", a.name)));
    }
    let to = a.to.unwrap_or_else(|| DEFAULT_LAYER.to_string());
    if to == a.name || !all.iter().any(|l| l.name == to) {
        return Err(bad(cmd, format!("no other layer `{to}` to move its curves to")));
    }
    all.retain(|l| l.name != a.name);
    let mut members = curve_layers(&s.doc);
    for layer in members.values_mut().filter(|l| **l == a.name) {
        layer.clone_from(&to);
    }
    let current = current_layer(&s.doc);
    let current = if current == a.name { DEFAULT_LAYER.to_string() } else { current };
    save(s, cmd, &all, &current, &members)?;
    reply(s)
}

fn current(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.layer.current";
    let a: DraftingLayerCurrentParams = parse(cmd, p)?;
    let all = layers(&s.doc);
    if !all.iter().any(|l| l.name == a.name) {
        return Err(bad(cmd, format!("no layer `{}`", a.name)));
    }
    let members = curve_layers(&s.doc);
    save(s, cmd, &all, &a.name, &members)?;
    reply(s)
}

fn assign(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.layer.assign";
    let a: DraftingLayerAssignParams = parse(cmd, p)?;
    let all = layers(&s.doc);
    if !all.iter().any(|l| l.name == a.layer) {
        return Err(bad(cmd, format!("no layer `{}`", a.layer)));
    }
    if a.curves.is_empty() {
        return Err(bad(cmd, "`curves` lists no curve"));
    }
    let alive = sketch_curves(s);
    if let Some(missing) = a.curves.iter().find(|c| !alive.contains(*c)) {
        return Err(bad(cmd, format!("the drawing has no curve `{missing}`")));
    }
    let mut members = curve_layers(&s.doc);
    for curve in a.curves {
        if a.layer == DEFAULT_LAYER {
            members.remove(&curve);
        } else {
            members.insert(curve, a.layer.clone());
        }
    }
    let current = current_layer(&s.doc);
    save(s, cmd, &all, &current, &members)?;
    reply(s)
}

/// After a command changed a drawing's sketch, the curves it made take a layer, as a drafting
/// program gives them: the layer of the curves the command worked on (`curve`, `curves` or
/// `entities`: a Break's pieces, an Offset, Mirror, Pattern or Copy keep their source's layer)
/// when those share one; else the layer of the curves it removed when they share one (a Trim
/// that replaced a curve by its pieces); else the current layer. Nothing changes for a design
/// that is no drawing. A note past its size limit is left as it was (the curves stay on `0`).
pub(crate) fn place_new_curves(s: &mut Session, before: &Document, params: &Value, command: &str) {
    // An import places its curves on their own layers.
    if !is_drafting(&s.doc) || command == "drafting.import_dxf" {
        return;
    }
    let Some(id) = drafting_sketch(&s.doc) else { return };
    let (Ok(after), Ok(earlier)) = (super::sketch_store::read(&s.doc, id), super::sketch_store::read(before, id)) else { return };
    let old: HashSet<&str> = earlier.curves.iter().map(|c| c.id.as_str()).collect();
    let now: HashSet<&str> = after.curves.iter().map(|c| c.id.as_str()).collect();
    let made: Vec<String> = after.curves.iter().map(|c| c.id.as_str()).filter(|c| !old.contains(c)).map(str::to_string).collect();
    let gone: Vec<&str> = earlier.curves.iter().map(|c| c.id.as_str()).filter(|c| !now.contains(c)).collect();
    if made.is_empty() && gone.is_empty() {
        return;
    }
    let members_before = curve_layers(before);
    let layer_before = |c: &str| members_before.get(c).map_or(DEFAULT_LAYER, String::as_str).to_string();
    let one = |layers: HashSet<String>| if layers.len() == 1 { layers.into_iter().next() } else { None };
    // The existing curves the command was given.
    let mut sources: Vec<&str> = Vec::new();
    if let Some(c) = params.get("curve").and_then(Value::as_str) {
        sources.push(c);
    }
    for key in ["curves", "entities"] {
        sources.extend(params.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).take(10_000));
    }
    let from_sources = one(sources.iter().filter(|c| old.contains(**c)).map(|c| layer_before(c)).collect());
    let from_removed = one(gone.iter().map(|c| layer_before(c)).collect());
    let target = from_sources.or(from_removed).unwrap_or_else(|| current_layer(&s.doc));
    let mut members = curve_layers(&s.doc);
    let had_members = !members.is_empty();
    for curve in made {
        if target == DEFAULT_LAYER {
            members.remove(&curve);
        } else {
            members.insert(curve, target.clone());
        }
    }
    if members.is_empty() && !had_members {
        return;
    }
    let all = layers(&s.doc);
    let current = current_layer(&s.doc);
    let _ = save(s, "drafting.layer.assign", &all, &current, &members);
}

/// A DXF layer's colour (AutoCAD index) as a layer colour: the standard ones, none for 7
/// (white or black: the sketch's own colours) and for the rest.
fn aci_colour(aci: i16) -> Option<String> {
    let rgb = match aci.abs() {
        1 => "#ff0000",
        2 => "#ffff00",
        3 => "#00ff00",
        4 => "#00ffff",
        5 => "#0000ff",
        6 => "#ff00ff",
        8 => "#808080",
        9 => "#c0c0c0",
        _ => return None,
    };
    Some(rgb.to_string())
}

/// A DXF linetype name as a layer line type.
fn dxf_linetype(name: &str) -> crate::schema::drafting::Linetype {
    use crate::schema::drafting::Linetype;
    let n = name.to_ascii_uppercase();
    if n.contains("CENTER") || n.contains("DASHDOT") || n.contains("PHANTOM") {
        Linetype::Dashdot
    } else if n.contains("DOT") {
        Linetype::Dotted
    } else if n.contains("DASH") || n.contains("HIDDEN") {
        Linetype::Dashed
    } else {
        Linetype::Continuous
    }
}

/// A DXF layer name as a drawing layer name (layer 0 for one that can't be one).
fn layer_name(name: &str) -> String {
    let n: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    let n = n.trim().to_string();
    if n.is_empty() { DEFAULT_LAYER.to_string() } else { n }
}

fn import_dxf(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.import_dxf";
    let _: DraftingImportDxfParams = parse(cmd, p)?;
    let id = drafting_sketch(&s.doc).ok_or_else(|| bad(cmd, "the drawing has no sketch"))?;
    if s.active_sketch != Some(id) {
        return Err(bad(cmd, "open the drawing first"));
    }
    let text = super::sketch_import::source_text(p, cmd, false)?;
    let (geom, table) = solidcraft_io::read_dxf_layers(&text).map_err(|e| bad(cmd, e.to_string()))?;
    let plain: Vec<_> = geom.iter().map(|(_, g)| g.clone()).collect();
    let bounds = super::sketch_import::bounds_of(&plain).ok_or_else(|| bad(cmd, "the DXF has no entities SolidCraft reads"))?;
    // The drawing's layers, with each DXF layer that has geometry added once, in file order.
    let mut all = layers(&s.doc);
    let mut order: Vec<String> = Vec::new();
    for (name, _) in &geom {
        let name = layer_name(name);
        if !order.contains(&name) {
            order.push(name);
        }
    }
    let mut created = Vec::new();
    for name in &order {
        if all.iter().any(|l| &l.name == name) || all.len() >= MAX_LAYERS {
            continue;
        }
        let info = table.iter().find(|l| layer_name(&l.name) == *name);
        all.push(Layer {
            name: name.clone(),
            color: info.and_then(|l| aci_colour(l.color)),
            linetype: info.map_or_else(Default::default, |l| dxf_linetype(&l.linetype)),
            weight: 0.0,
            visible: info.is_none_or(|l| l.color >= 0),
            locked: false,
        });
        created.push(name.clone());
    }
    let mut members = curve_layers(&s.doc);
    let mut by_layer = serde_json::Map::new();
    let mut total = 0usize;
    for name in &order {
        let target = if all.iter().any(|l| &l.name == name) { name.clone() } else { DEFAULT_LAYER.to_string() };
        let group: Vec<_> = geom.iter().filter(|(l, _)| layer_name(l) == *name).map(|(_, g)| g.clone()).collect();
        let before = sketch_curves(s);
        super::sketch_import::insert_geometry(s, p, cmd, &group, bounds)?;
        let made: Vec<String> = sketch_curves(s).into_iter().filter(|c| !before.contains(c)).collect();
        total += made.len();
        by_layer.insert(target.clone(), json!(made.len()));
        for curve in made {
            if target == DEFAULT_LAYER {
                members.remove(&curve);
            } else {
                members.insert(curve, target.clone());
            }
        }
    }
    let current = current_layer(&s.doc);
    save(s, cmd, &all, &current, &members)?;
    Ok(json!({"curves": total, "layers_created": created, "by_layer": by_layer}))
}

pub use crate::schema::drafting::{DraftingLayer as Layer, Linetype as LayerLinetype};

/// How a drawing's layers draw the curves of sketch `sketch`: each curve's layer (layer `0` for
/// the rest). None unless `doc` is a drawing and `sketch` is its sketch.
pub struct Looks {
    default: Layer,
    by_curve: HashMap<String, Layer>,
}

impl Looks {
    /// The layer curve `id` is drawn with.
    pub fn of(&self, id: &str) -> &Layer {
        self.by_curve.get(id).unwrap_or(&self.default)
    }
}

/// The layer looks of `doc`'s drawing sketch, when `sketch` is it.
pub fn looks_for(doc: &Document, sketch: u64) -> Option<Looks> {
    if !is_drafting(doc) || drafting_sketch(doc) != Some(sketch) {
        return None;
    }
    let all = layers(doc);
    let default = all.first().cloned().unwrap_or_else(Layer::default_layer);
    let by_name: HashMap<&str, &Layer> = all.iter().map(|l| (l.name.as_str(), l)).collect();
    let by_curve = curve_layers(doc).into_iter().filter_map(|(curve, layer)| by_name.get(layer.as_str()).map(|l| (curve, (*l).clone()))).collect();
    Some(Looks { default, by_curve })
}

#[cfg(test)]
#[path = "drafting_layers_tests.rs"]
mod tests;
