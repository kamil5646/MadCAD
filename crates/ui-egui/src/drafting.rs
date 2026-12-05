//! MadCAD 2D drawings in the window (`solidcraft_engine::cmd::drafting`): File > New 2D Drawing,
//! a ribbon of the SKETCH tab alone, a view that pans and zooms but never turns, and the
//! drawing's sketch kept open (after opening the file, Undo or Finish Sketch run by a script).

use std::collections::HashSet;

use serde_json::json;
use solidcraft_engine::CommandSpec;
use solidcraft_engine::cmd::drafting_layers::{self, Layer, LayerLinetype};

use crate::SolveApp;
use crate::navigation::NavCaps;

/// How the view moves in a 2D drawing: pan, zoom and pick, never orbit.
pub(crate) const NAV: NavCaps = NavCaps { orbit: false, pick: true };

/// Whether the active design is a 2D drawing.
pub fn active(app: &SolveApp) -> bool {
    solidcraft_engine::cmd::drafting::is_drafting(&app.session.doc)
}

/// File > New 2D Drawing: a new design in `units` ("mm", "in" or "preferred") made a drawing,
/// with its sketch open and the view looking straight at it.
pub fn new_drawing(app: &mut SolveApp, units: &str) {
    crate::documents::new_design(app);
    // A busy file picker keeps the design that was there: nothing to turn into a drawing.
    if app.home.open || !crate::documents::active_is_blank(app) {
        return;
    }
    if units != "preferred" {
        crate::prefs::apply_new_design_units(app, units);
    }
    let name = app.tr("drafting.sketch_name").to_string();
    match app.run("drafting.start", json!({"name": name})) {
        Ok(_) => entered(app),
        Err(e) => app.set_status(e, true),
    }
}

/// Every frame: a drawing whose sketch is not open gets it opened again. A refusal is shown once
/// per design revision instead of being retried every frame.
pub fn tick(app: &mut SolveApp, ctx: &egui::Context) {
    if !active(app) || app.session.active_sketch.is_some() || app.tool.is_some() || app.dialog.is_some() || app.file_picker_busy() {
        return;
    }
    let failed = egui::Id::new("madcad_drafting_failed");
    let revision = app.session.revision;
    if ctx.data(|d| d.get_temp::<u64>(failed)) == Some(revision) {
        return;
    }
    match app.run("drafting.edit", json!({})) {
        Ok(_) => entered(app),
        Err(e) => {
            ctx.data_mut(|d| d.insert_temp(failed, app.session.revision));
            app.set_status(e, true);
        }
    }
}

fn entered(app: &mut SolveApp) {
    app.ui.tab = "SKETCH".to_string();
    crate::dialogs::look_at_sketch(app);
}

/// A ribbon panel's commands for the active design: in a drawing, FINISH SKETCH offers Convert to
/// 3D Design in place of Finish and Cancel (its sketch is the drawing; leaving it would only open
/// it again); in any other design the drawing's own commands (`drafting.*`) are left out.
pub fn panel_filter(app: &SolveApp, tab: &str, panel: &str, cmds: &mut Vec<&'static CommandSpec>) {
    if !active(app) {
        cmds.retain(|c| !c.id.starts_with("drafting."));
    } else if tab == "SKETCH" && panel == "FINISH SKETCH" {
        cmds.retain(|c| !matches!(c.id, "sketch.finish" | "sketch.cancel" | "sketch.finish_auto_constrain"));
    }
}

/// The active design's layer looks, when it is a 2D drawing (`drafting_layers::looks_for`).
pub(crate) fn looks(app: &SolveApp) -> Option<drafting_layers::Looks> {
    let doc = &app.session.doc;
    drafting_layers::looks_for(doc, solidcraft_engine::cmd::drafting::drafting_sketch(doc)?)
}

/// The curves of a drawing that can't be picked: those on hidden or locked layers.
pub(crate) fn blocked_curves(app: &SolveApp) -> HashSet<String> {
    let Some(looks) = looks(app) else { return HashSet::new() };
    let sketch = solidcraft_engine::cmd::drafting::drafting_sketch(&app.session.doc);
    let Some(sk) = sketch.and_then(|id| app.session.doc.sketch(id).ok()) else { return HashSet::new() };
    sk.curves
        .iter()
        .filter(|c| {
            let l = looks.of(&c.id);
            !l.visible || l.locked
        })
        .map(|c| c.id.clone())
        .collect()
}

/// A layer's line weight as a stroke width in points (None: the default width).
pub(crate) fn stroke_width(layer: &Layer) -> Option<f32> {
    (layer.weight > 0.0).then(|| (1.0 + layer.weight * 6.0).clamp(1.0, 13.0) as f32)
}

/// A layer's line type as a `viewport::sketch_segments` mode (None: solid).
pub(crate) fn dash_mode(layer: &Layer) -> Option<u8> {
    match layer.linetype {
        LayerLinetype::Continuous => None,
        LayerLinetype::Dashed => Some(1),
        LayerLinetype::Dashdot => Some(2),
        LayerLinetype::Dotted => Some(4),
    }
}

#[cfg(test)]
#[path = "drafting_tests.rs"]
mod tests;
