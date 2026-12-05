//! Hatching and drawing settings of MadCAD 2D drawings (`drafting`).
//!
//! A hatch fills the closed area of the drawing sketch around a point (`at`) with parallel lines
//! (`lines`) or two crossing sets (`cross`) at an angle and spacing, on a layer. It keeps only that
//! point, so it follows the area as the drawing changes; while no closed area is around it, it
//! draws nothing. Hatches live in the drawing's metadata note (`hatches`), like its layers.
//!
//! `drafting.settings` keeps the drawing's own choices: `reference_dimensions` makes new sketch
//! dimensions measure only (driven) unless they are given a value.

use serde_json::{Map, Value, json};
use solidcraft_doc::Document;
use solidcraft_geom::{Region2, Vec2};
use solidcraft_sketch::Profile;

use super::CommandSpec;
use super::drafting::{drafting_sketch, entry_map, is_drafting, write_drafting};
use super::drafting_layers::{DEFAULT_LAYER, current_layer, layers};
use crate::params::bad;
use crate::schema::drafting::{
    DraftingHatch, DraftingHatchAddParams, DraftingHatchRemoveParams, DraftingHatchSetParams, DraftingHatchesResult, DraftingSettingsParams,
    DraftingSettingsResult, HatchPattern,
};
use crate::schema::{TypedContract, output_schema_for};
use crate::{Result, Session};

/// The most hatches a drawing takes.
pub const MAX_HATCHES: usize = 500;
/// The most hatch lines drawn for one hatch (a tiny spacing over a big area is thinned out).
pub const MAX_LINES: usize = 20_000;
/// The narrowest spacing, in mm.
pub const MIN_SPACING: f64 = 0.05;
/// The widest spacing, in mm.
pub const MAX_SPACING: f64 = 10_000.0;

const ADD_CONTRACT: TypedContract<DraftingHatchAddParams> = TypedContract::new();
const SET_CONTRACT: TypedContract<DraftingHatchSetParams> = TypedContract::new();
const REMOVE_CONTRACT: TypedContract<DraftingHatchRemoveParams> = TypedContract::new();
const SETTINGS_CONTRACT: TypedContract<DraftingSettingsParams> = TypedContract::new();

fn drafting_enabled(s: &Session) -> std::result::Result<(), String> {
    if is_drafting(&s.doc) { Ok(()) } else { Err("the design is not a 2D drawing".into()) }
}

fn in_drawing_sketch(s: &Session) -> std::result::Result<(), String> {
    drafting_enabled(s)?;
    if s.active_sketch.is_some() && s.active_sketch == drafting_sketch(&s.doc) { Ok(()) } else { Err("open the drawing first".into()) }
}

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("drafting.hatch.add", "Hatch", crate::checked!("drafting.hatch.add", add))
        .at("SKETCH", "CREATE")
        .icon("boundary_fill")
        .doc_only()
        .enabled(in_drawing_sketch)
        .contract(&ADD_CONTRACT)
        .output(output_schema_for::<DraftingHatchesResult>)
        .params("at: [x,y] inside a closed area of the drawing; pattern?: lines|cross (default lines), angle?: degrees (default 45), spacing?: mm (default 3), layer?: (default the current layer) → hatches, created"),
    CommandSpec::new("drafting.hatch.set", "Change Hatch", crate::checked!("drafting.hatch.set", set))
        .icon("boundary_fill")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&SET_CONTRACT)
        .output(output_schema_for::<DraftingHatchesResult>)
        .params("id; any of at, pattern, angle, spacing, layer → hatches"),
    CommandSpec::new("drafting.hatch.remove", "Delete Hatch", crate::checked!("drafting.hatch.remove", remove))
        .icon("delete")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&REMOVE_CONTRACT)
        .output(output_schema_for::<DraftingHatchesResult>)
        .params("ids: [hatch ids] → hatches"),
    CommandSpec::new("drafting.settings", "Drawing Settings", crate::checked!("drafting.settings", settings))
        .icon("settings")
        .doc_only()
        .enabled(drafting_enabled)
        .contract(&SETTINGS_CONTRACT)
        .output(output_schema_for::<DraftingSettingsResult>)
        .params("reference_dimensions?: bool (new dimensions measure only unless given a value) → the settings"),
];

/// The drawing's hatches as saved (malformed ones skipped).
pub fn hatches(doc: &Document) -> Vec<DraftingHatch> {
    entry_map(doc)
        .get("hatches")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_HATCHES)
        .filter_map(|v| serde_json::from_value::<DraftingHatch>(v.clone()).ok())
        .filter(|h| h.at.iter().all(|c| c.is_finite()) && h.angle.is_finite() && h.spacing.is_finite())
        .map(|mut h| {
            h.spacing = h.spacing.clamp(MIN_SPACING, MAX_SPACING);
            h
        })
        .collect()
}

/// Whether new sketch dimensions of the drawing measure only (when given no value).
pub fn reference_dimensions(doc: &Document) -> bool {
    is_drafting(doc) && entry_map(doc).get("reference_dimensions").and_then(Value::as_bool).unwrap_or(false)
}

/// The closed area of `profiles` around `at`: the smallest one holding it (an inner area, not
/// the one around it); a hole of an area is outside it.
pub fn area_at(profiles: &[Profile], at: Vec2) -> Option<&Region2> {
    profiles.iter().filter(|p| p.region.contains(at)).min_by(|a, b| a.area.total_cmp(&b.area)).map(|p| &p.region)
}

/// The lines of a hatch over `region` (its holes left empty): parallel lines `spacing` apart at
/// `angle` degrees, and a second set across them for `cross`. Thinned out to [`MAX_LINES`].
pub fn hatch_lines(region: &Region2, pattern: HatchPattern, angle: f64, spacing: f64) -> Vec<(Vec2, Vec2)> {
    let tol = 0.01;
    let rings: Vec<Vec<Vec2>> = region.loops().map(|l| l.polyline(tol).into_vec()).filter(|r| r.len() >= 3).collect();
    if rings.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let angles: &[f64] = match pattern {
        HatchPattern::Lines => &[0.0],
        HatchPattern::Cross => &[0.0, 90.0],
    };
    for extra in angles {
        let a = (angle + extra).to_radians();
        let (sin, cos) = a.sin_cos();
        // Turn the area so the hatch lines run along x, cut it with rows, turn the pieces back.
        let turn = |p: Vec2| Vec2::new(p.x * cos + p.y * sin, -p.x * sin + p.y * cos);
        let back = |p: Vec2| Vec2::new(p.x * cos - p.y * sin, p.x * sin + p.y * cos);
        let turned: Vec<Vec<Vec2>> = rings.iter().map(|r| r.iter().map(|p| turn(*p)).collect()).collect();
        let (lo, hi) = turned.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        if !(lo.is_finite() && hi.is_finite()) {
            continue;
        }
        let rows = ((hi - lo) / spacing).ceil();
        let step = if rows > MAX_LINES as f64 { (hi - lo) / MAX_LINES as f64 } else { spacing };
        let mut y = (lo / step).floor() * step + step * 0.5;
        while y < hi && out.len() < MAX_LINES * angles.len() {
            let mut xs: Vec<f64> = Vec::new();
            for ring in &turned {
                for (i, a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    // Half-open rows: a vertex on the row counts once.
                    if (a.y <= y) != (b.y <= y) {
                        xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for [x0, x1] in xs.as_chunks::<2>().0 {
                out.push((back(Vec2::new(*x0, y)), back(Vec2::new(*x1, y))));
            }
            y += step;
        }
    }
    out
}

/// Each hatch of the drawing with its lines in sketch coordinates, given the drawing sketch's
/// closed areas (`profiles`, from the evaluated design).
pub fn drawing_hatch_lines(doc: &Document, profiles: &[Profile]) -> Vec<(DraftingHatch, Vec<(Vec2, Vec2)>)> {
    hatches(doc)
        .into_iter()
        .map(|h| {
            let lines = area_at(profiles, Vec2::new(h.at[0], h.at[1])).map(|r| hatch_lines(r, h.pattern, h.angle, h.spacing)).unwrap_or_default();
            (h, lines)
        })
        .collect()
}

fn drawing_profiles(s: &Session) -> Vec<Profile> {
    let Some(id) = drafting_sketch(&s.doc) else { return Vec::new() };
    s.world_state().sketch(id).map(|ss| ss.profiles.clone()).unwrap_or_default()
}

fn save(s: &mut Session, cmd: &str, all: &[DraftingHatch]) -> Result<()> {
    let mut note: Map<String, Value> = entry_map(&s.doc);
    if all.is_empty() {
        note.remove("hatches");
    } else {
        note.insert("hatches".into(), json!(all));
    }
    write_drafting(s, cmd, Some(note))
}

fn reply(s: &Session, created: Option<String>) -> Result<Value> {
    serde_json::to_value(DraftingHatchesResult { hatches: hatches(&s.doc), created, param_warnings: Vec::new() })
        .map_err(|e| crate::EngineError::Other(e.to_string()))
}

fn parse<T: serde::de::DeserializeOwned>(cmd: &str, p: &Value) -> Result<T> {
    serde_json::from_value(p.clone()).map_err(|e| bad(cmd, e.to_string()))
}

fn check(cmd: &str, s: &Session, at: [f64; 2], spacing: f64, angle: f64, layer: &str) -> Result<()> {
    if !at.iter().all(|c| c.is_finite()) || !angle.is_finite() {
        return Err(bad(cmd, "`at` and `angle` must be finite numbers"));
    }
    if !(spacing.is_finite() && (MIN_SPACING..=MAX_SPACING).contains(&spacing)) {
        return Err(bad(cmd, format!("`spacing` is {MIN_SPACING} to {MAX_SPACING} mm")));
    }
    if !layers(&s.doc).iter().any(|l| l.name == layer) {
        return Err(bad(cmd, format!("no layer `{layer}`")));
    }
    if area_at(&drawing_profiles(s), Vec2::new(at[0], at[1])).is_none() {
        return Err(bad(cmd, "no closed area of the drawing is around `at`"));
    }
    Ok(())
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.hatch.add";
    let a: DraftingHatchAddParams = parse(cmd, p)?;
    let mut all = hatches(&s.doc);
    if all.len() >= MAX_HATCHES {
        return Err(bad(cmd, format!("a drawing has at most {MAX_HATCHES} hatches")));
    }
    let layer = a.layer.unwrap_or_else(|| current_layer(&s.doc));
    let (angle, spacing) = (a.angle.unwrap_or(45.0), a.spacing.unwrap_or(3.0));
    check(cmd, s, a.at, spacing, angle, &layer)?;
    let id = (1..).map(|n| format!("h{n}")).find(|id| !all.iter().any(|h| &h.id == id)).unwrap_or_else(|| "h0".into());
    all.push(DraftingHatch { id: id.clone(), at: a.at, pattern: a.pattern.unwrap_or_default(), angle, spacing, layer });
    save(s, cmd, &all)?;
    reply(s, Some(id))
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.hatch.set";
    let a: DraftingHatchSetParams = parse(cmd, p)?;
    let mut all = hatches(&s.doc);
    let i = all.iter().position(|h| h.id == a.id).ok_or_else(|| bad(cmd, format!("no hatch `{}`", a.id)))?;
    let Some(mut h) = all.get(i).cloned() else { return Err(bad(cmd, format!("no hatch `{}`", a.id))) };
    if let Some(at) = a.at {
        h.at = at;
    }
    if let Some(pattern) = a.pattern {
        h.pattern = pattern;
    }
    if let Some(angle) = a.angle {
        h.angle = angle;
    }
    if let Some(spacing) = a.spacing {
        h.spacing = spacing;
    }
    if let Some(layer) = a.layer {
        h.layer = layer;
    }
    check(cmd, s, h.at, h.spacing, h.angle, &h.layer)?;
    if let Some(slot) = all.get_mut(i) {
        *slot = h;
    }
    save(s, cmd, &all)?;
    reply(s, None)
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.hatch.remove";
    let a: DraftingHatchRemoveParams = parse(cmd, p)?;
    let mut all = hatches(&s.doc);
    if let Some(missing) = a.ids.iter().find(|id| !all.iter().any(|h| &h.id == *id)) {
        return Err(bad(cmd, format!("no hatch `{missing}`")));
    }
    all.retain(|h| !a.ids.contains(&h.id));
    save(s, cmd, &all)?;
    reply(s, None)
}

fn settings(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "drafting.settings";
    let a: DraftingSettingsParams = parse(cmd, p)?;
    if let Some(on) = a.reference_dimensions {
        let mut note = entry_map(&s.doc);
        if on {
            note.insert("reference_dimensions".into(), json!(true));
        } else {
            note.remove("reference_dimensions");
        }
        write_drafting(s, cmd, Some(note))?;
    }
    serde_json::to_value(DraftingSettingsResult { reference_dimensions: reference_dimensions(&s.doc), param_warnings: Vec::new() })
        .map_err(|e| crate::EngineError::Other(e.to_string()))
}

/// The layer a hatch is drawn with: its own, or layer `0` when that is gone.
pub fn hatch_layer<'a>(all: &'a [super::drafting_layers::Layer], hatch: &DraftingHatch) -> Option<&'a super::drafting_layers::Layer> {
    all.iter().find(|l| l.name == hatch.layer).or_else(|| all.iter().find(|l| l.name == DEFAULT_LAYER))
}

#[cfg(test)]
#[path = "drafting_hatch_tests.rs"]
mod tests;
