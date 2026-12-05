//! MadCAD 2D drawings (drafting): a design that is one sketch on the XY plane, kept open as a
//! drawing sheet, with the 3D tools put away.
//!
//! A drawing is an ordinary design. What makes it one is a note in the design's metadata, under
//! MadCAD's reverse-DNS key ([`NAMESPACE`]): `{"drafting": {"sketch": <feature id>}}`. Metadata
//! is kept as it is by every SolidCraft release, so a drawing opens anywhere (an older MadCAD
//! or SolidCraft shows it as a design with one sketch) and nothing in the design format changes.
//!
//! - `drafting.start` turns a blank design into a drawing and opens its sketch.
//! - `drafting.edit` opens the drawing's sketch again (the UI calls it whenever the drawing has
//!   no sketch open: after opening the file, after Undo); a deleted sketch is made again.
//! - `drafting.to_3d` removes the note: the design becomes an ordinary 3D design.

use serde_json::{Map, Value, json};
use solidcraft_doc::metadata::Owner;
use solidcraft_doc::{Document, FeatureKind};

use super::CommandSpec;
use crate::params::{bad, str_};
use crate::schema::drafting::{DraftingEditParams, DraftingSketchResult, DraftingStartParams, DraftingTo3dParams, DraftingTo3dResult};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

/// MadCAD's key in a design's metadata.
pub const NAMESPACE: &str = "pl.madmagsystem.madcad";
/// The drawing's entry under [`NAMESPACE`].
const DRAFTING: &str = "drafting";
/// The name a drawing's sketch gets when none is given.
const DEFAULT_NAME: &str = "Drawing";
/// The longest sketch name `drafting.start` takes.
const MAX_NAME: usize = 200;

const START_CONTRACT: TypedContract<DraftingStartParams> = TypedContract::new();
const EDIT_CONTRACT: TypedContract<DraftingEditParams> = TypedContract::new();
const TO_3D_CONTRACT: TypedContract<DraftingTo3dParams> = TypedContract::new();

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("drafting.start", "New 2D Drawing", crate::checked!("drafting.start", start))
        .icon("sketch")
        .doc_only()
        .contract(&START_CONTRACT)
        .output(output_schema_for::<DraftingSketchResult>)
        .params("name?: the drawing sketch's name (default Drawing). Only on a blank design: makes one sketch on XY, opens it and marks the design as a 2D drawing → sketch, created"),
    CommandSpec::new("drafting.edit", "Open 2D Drawing", crate::checked!("drafting.edit", edit))
        .icon("sketch")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&EDIT_CONTRACT)
        .output(output_schema_for::<DraftingSketchResult>)
        .params("Opens the 2D drawing's sketch for editing; a deleted one is made again on XY (one undo step) → sketch, created"),
    CommandSpec::new("drafting.to_3d", "Convert to 3D Design", crate::checked!("drafting.to_3d", to_3d))
        .at("SKETCH", "FINISH SKETCH")
        .icon("finish")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&TO_3D_CONTRACT)
        .output(output_schema_for::<DraftingTo3dResult>)
        .params("Makes the 2D drawing an ordinary 3D design: the sketch stays, the 3D tools come back; Undo makes it a drawing again → drafting: false"),
];

/// Whether `doc` is a 2D drawing.
pub fn is_drafting(doc: &Document) -> bool {
    entry(doc).is_some()
}

/// The 2D drawing's sketch: the one its note names while it is a sketch of the design, else the
/// design's first sketch. None for a design that is no drawing, or has no sketch left.
pub fn drafting_sketch(doc: &Document) -> Option<u64> {
    let entry = entry(doc)?;
    let is_sketch = |id: u64| doc.features.iter().any(|f| f.id == id && matches!(f.kind, FeatureKind::Sketch { .. }));
    entry
        .get("sketch")
        .and_then(Value::as_u64)
        .filter(|id| is_sketch(*id))
        .or_else(|| doc.features.iter().find(|f| matches!(f.kind, FeatureKind::Sketch { .. })).map(|f| f.id))
}

fn entry(doc: &Document) -> Option<&Map<String, Value>> {
    doc.metadata.get(NAMESPACE)?.get(DRAFTING)?.as_object()
}

fn drafting_enabled(s: &Session) -> std::result::Result<(), String> {
    if is_drafting(&s.doc) { Ok(()) } else { Err("the design is not a 2D drawing".into()) }
}

/// The drawing's note as an object (empty for a design that is no drawing).
pub(crate) fn entry_map(doc: &Document) -> Map<String, Value> {
    entry(doc).cloned().unwrap_or_default()
}

/// Write the drawing's note (None removes it), keeping whatever else MadCAD's metadata object
/// holds; the object goes when nothing is left in it. Only a real change touches the design.
pub(crate) fn write_drafting(s: &mut Session, cmd: &str, note: Option<Map<String, Value>>) -> Result<()> {
    let mut ours = s.doc.metadata.get(NAMESPACE).and_then(Value::as_object).cloned().unwrap_or_default();
    match note {
        Some(note) => {
            ours.insert(DRAFTING.into(), Value::Object(note));
        }
        None => {
            ours.remove(DRAFTING);
        }
    }
    let value = if ours.is_empty() { Value::Null } else { Value::Object(ours) };
    let mut next = s.doc.metadata.clone();
    next.set(Owner::Design, NAMESPACE, value).map_err(|e| bad(cmd, e.to_string()))?;
    if next != s.doc.metadata {
        s.doc_mut().metadata = next;
    }
    Ok(())
}

/// Point the note at `sketch` (None: the design stops being a drawing), keeping its layers.
fn write_entry(s: &mut Session, cmd: &str, sketch: Option<u64>) -> Result<()> {
    let note = sketch.map(|id| {
        let mut note = entry_map(&s.doc);
        note.insert("sketch".into(), json!(id));
        note
    });
    write_drafting(s, cmd, note)
}

/// Make the drawing sketch on XY and return its id.
fn create_sketch(s: &mut Session, cmd: &str, name: &str) -> Result<u64> {
    let create = super::find_command("sketch.create").ok_or_else(|| bad(cmd, "sketch.create is missing"))?;
    let reply = (create.run)(s, &json!({"plane": "XY", "name": name}))?;
    reply.get("sketch").and_then(Value::as_u64).ok_or_else(|| bad(cmd, "sketch.create returned no sketch"))
}

fn reply(sketch: u64, created: bool) -> Result<Value> {
    serde_json::to_value(DraftingSketchResult { sketch, created, param_warnings: Vec::new() }).map_err(|e| crate::EngineError::Other(e.to_string()))
}

fn start(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.start";
    let name = match p.get("name") {
        None | Some(Value::Null) => DEFAULT_NAME,
        Some(Value::String(_)) => str_(p, "name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or(DEFAULT_NAME),
        Some(_) => return Err(bad(cmd, "`name` must be text")),
    };
    if name.chars().count() > MAX_NAME {
        return Err(bad(cmd, format!("`name` is longer than {MAX_NAME} characters")));
    }
    if is_drafting(&s.doc) {
        return Err(bad(cmd, "the design is already a 2D drawing"));
    }
    if !s.doc.features.is_empty() || s.active_sketch.is_some() {
        return Err(bad(cmd, "a 2D drawing starts from a blank design (File > New 2D Drawing)"));
    }
    let sketch = create_sketch(s, cmd, name)?;
    write_entry(s, cmd, Some(sketch))?;
    reply(sketch, true)
}

fn edit(s: &mut Session, _p: &Value) -> Result<Value> {
    let cmd = "drafting.edit";
    if !is_drafting(&s.doc) {
        return Err(bad(cmd, "the design is not a 2D drawing"));
    }
    let open = drafting_sketch(&s.doc);
    // Compared by id only: the sketch itself is read through `sketch.edit` and `sketch.create`.
    if s.active_sketch.is_some() {
        return match open.filter(|id| s.active_sketch == Some(*id)) {
            Some(sketch) => reply(sketch, false),
            None => Err(bad(cmd, "another sketch is open: finish it first")),
        };
    }
    match open {
        Some(sketch) => {
            let edit = super::find_command("sketch.edit").ok_or_else(|| bad(cmd, "sketch.edit is missing"))?;
            (edit.run)(s, &json!({"sketch": sketch}))?;
            // The note follows the sketch actually used (the first one, when the named one went).
            write_entry(s, cmd, Some(sketch))?;
            reply(sketch, false)
        }
        None => {
            let sketch = create_sketch(s, cmd, DEFAULT_NAME)?;
            write_entry(s, cmd, Some(sketch))?;
            reply(sketch, true)
        }
    }
}

fn to_3d(s: &mut Session, _p: &Value) -> Result<Value> {
    let cmd = "drafting.to_3d";
    if !is_drafting(&s.doc) {
        return Err(bad(cmd, "the design is not a 2D drawing"));
    }
    write_entry(s, cmd, None)?;
    serde_json::to_value(DraftingTo3dResult { drafting: false, param_warnings: Vec::new() }).map_err(|e| crate::EngineError::Other(e.to_string()))
}

#[cfg(test)]
#[path = "drafting_tests.rs"]
mod tests;
