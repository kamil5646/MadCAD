//! The Layers section of the sketch palette in a MadCAD 2D drawing (`crate::drafting`): the
//! layers with the current one picked, the current layer's name, colour, line type, weight,
//! visibility and lock, and New Layer, Delete Layer and Move Selection Here. It only reads the
//! design; what it changes runs afterwards as `drafting.layer.*` commands.

use serde_json::{Value, json};
use solidcraft_engine::cmd::drafting_layers::{self, DEFAULT_LAYER, Layer, LayerLinetype};

use crate::SolveApp;

/// The line types in the order the menu lists them, with their message ids.
const LINETYPES: [(LayerLinetype, &str, &str); 4] = [
    (LayerLinetype::Continuous, "continuous", "drafting.linetype_continuous"),
    (LayerLinetype::Dashed, "dashed", "drafting.linetype_dashed"),
    (LayerLinetype::Dashdot, "dashdot", "drafting.linetype_dashdot"),
    (LayerLinetype::Dotted, "dotted", "drafting.linetype_dotted"),
];

/// The line weights the menu offers, in mm (0: the default weight).
const WEIGHTS: [f64; 9] = [0.0, 0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4];

/// A change the section asks for: a command and its parameters.
pub(crate) type Change = (&'static str, Value);

/// The name a new layer gets: `Layer N` (translated) with the first N not taken.
fn new_name(app: &SolveApp, layers: &[Layer]) -> String {
    let base = app.tr("drafting.new_layer_name").to_string();
    (1..=drafting_layers::MAX_LAYERS + 1).map(|n| format!("{base} {n}")).find(|name| !layers.iter().any(|l| &l.name == name)).unwrap_or(base)
}

/// The Layers section. `selected` are the selected curves of the drawing sketch.
pub(crate) fn section(app: &SolveApp, ui: &mut egui::Ui, selected: &[String]) -> Option<Change> {
    let doc = &app.session.doc;
    let layers = drafting_layers::layers(doc);
    let current = drafting_layers::current_layer(doc);
    let members = drafting_layers::curve_layers(doc);
    let reference = solidcraft_engine::cmd::drafting_hatch::reference_dimensions(doc);
    let mut change: Option<Change> = None;
    // Dimensions that only measure, as a drafting program's (on: new dimensions get no value).
    if crate::ui_kit::checkbox_row(ui, "drafting_reference_dimensions", app.tr("drafting.reference_dimensions"), reference) {
        change = Some(("drafting.settings", json!({"reference_dimensions": !reference})));
    }
    crate::ui_kit::section(ui, "drafting_layers", app.tr("drafting.layers"), true, |ui| {
        // The layers: a click makes one current. A colour mark, the name, and (hidden, locked).
        for layer in &layers {
            let count = members.values().filter(|l| **l == layer.name).count();
            let mut text = layer.name.clone();
            if layer.name != DEFAULT_LAYER && count > 0 {
                text.push_str(&format!(" ({count})"));
            }
            if !layer.visible {
                text.push_str(&format!(" · {}", app.tr("drafting.hidden")));
            }
            if layer.locked {
                text.push_str(&format!(" · {}", app.tr("drafting.locked")));
            }
            let response = ui
                .horizontal(|ui| {
                    let (mark, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    let t = crate::theme::Tokens::get();
                    let fill = layer.rgb().map_or(t.sketch, |[r, g, b]| crate::theme::model_color([r, g, b]));
                    ui.painter().rect_filled(mark, 2.0, fill);
                    crate::ui_kit::list_picker(ui, &format!("layer:{}", layer.name), &text, layer.name == current)
                })
                .inner;
            crate::scenario::publish_handle(&format!("drafting_layer:{}", layer.name), response.rect.center());
            if response.clicked() && layer.name != current {
                change = Some(("drafting.layer.current", json!({"name": layer.name})));
            }
        }
        ui.horizontal(|ui| {
            let add = crate::ui_kit::button(ui, app.tr("drafting.add_layer"), crate::ui_kit::Button::Normal);
            crate::scenario::publish_handle("drafting_layers:add", add.rect.center());
            if add.clicked() {
                change = Some(("drafting.layer.add", json!({"name": new_name(app, &layers), "current": true})));
            }
            let can_move = !selected.is_empty();
            let mv = crate::ui_kit::button(ui, app.tr("drafting.move_here"), crate::ui_kit::Button::Enabled(can_move));
            crate::scenario::publish_handle("drafting_layers:move_here", mv.rect.center());
            if mv.clicked() {
                change = Some(("drafting.layer.assign", json!({"curves": selected, "layer": current})));
            }
        });
        // The current layer's look.
        let Some(layer) = layers.iter().find(|l| l.name == current) else { return };
        let name_id = egui::Id::new(("drafting_layer_name", &layer.name));
        let mut name = ui.data(|d| d.get_temp::<String>(name_id)).unwrap_or_else(|| layer.name.clone());
        crate::ui_kit::row(ui, app.tr("drafting.layer_name"), |ui| {
            ui.add_enabled_ui(layer.name != DEFAULT_LAYER, |ui| {
                let (_, submitted) = crate::ui_kit::text_field(ui, &mut name, &layer.name);
                if submitted && name.trim() != layer.name && !name.trim().is_empty() {
                    change = Some(("drafting.layer.set", json!({"name": layer.name, "rename": name.trim()})));
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(name_id, name));
        crate::ui_kit::row(ui, app.tr("drafting.layer_color"), |ui| {
            let mut own = layer.color.is_some();
            if crate::ui_kit::checkbox(ui, "", &mut own).on_hover_text(app.tr("drafting.layer_color_tip")).changed() {
                let color = if own { json!("#2f80ed") } else { Value::Null };
                change = Some(("drafting.layer.set", json!({"name": layer.name, "color": color})));
            }
            if let Some(mut rgb) = layer.rgb() {
                let before = rgb;
                crate::ui_kit::color_field(ui, &mut rgb);
                if rgb != before {
                    let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                    change = Some(("drafting.layer.set", json!({"name": layer.name, "color": hex})));
                }
            }
        });
        crate::ui_kit::row(ui, app.tr("drafting.layer_linetype"), |ui| {
            let names: Vec<&str> = LINETYPES.iter().map(|(_, _, label)| app.tr(label)).collect();
            let mut index = LINETYPES.iter().position(|(t, _, _)| *t == layer.linetype).unwrap_or(0);
            let before = index;
            crate::ui_kit::dropdown(ui, "drafting_layer_linetype", &mut index, &names);
            if index != before
                && let Some((_, key, _)) = LINETYPES.get(index)
            {
                change = Some(("drafting.layer.set", json!({"name": layer.name, "linetype": key})));
            }
        });
        crate::ui_kit::row(ui, app.tr("drafting.layer_weight"), |ui| {
            let names: Vec<String> =
                WEIGHTS.iter().map(|w| if *w == 0.0 { app.tr("drafting.weight_default").to_string() } else { format!("{w:.2} mm") }).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut index = WEIGHTS.iter().position(|w| (w - layer.weight).abs() < 1e-9).unwrap_or(0);
            let before = index;
            crate::ui_kit::dropdown(ui, "drafting_layer_weight", &mut index, &refs);
            if index != before
                && let Some(w) = WEIGHTS.get(index)
            {
                change = Some(("drafting.layer.set", json!({"name": layer.name, "weight": w})));
            }
        });
        if crate::ui_kit::checkbox_row(ui, "drafting_layer_visible", app.tr("drafting.layer_visible"), layer.visible) {
            change = Some(("drafting.layer.set", json!({"name": layer.name, "visible": !layer.visible})));
        }
        if crate::ui_kit::checkbox_row(ui, "drafting_layer_locked", app.tr("drafting.layer_locked"), layer.locked) {
            change = Some(("drafting.layer.set", json!({"name": layer.name, "locked": !layer.locked})));
        }
        if layer.name != DEFAULT_LAYER {
            let delete = crate::ui_kit::button(ui, app.tr("drafting.delete_layer"), crate::ui_kit::Button::Normal);
            crate::scenario::publish_handle("drafting_layers:delete", delete.rect.center());
            if delete.clicked() {
                change = Some(("drafting.layer.remove", json!({"name": layer.name})));
            }
        }
    });
    change
}

/// The print choices kept while the window is open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PrintChoice {
    paper: usize,
    portrait: bool,
    scale: usize,
    monochrome: bool,
}

const PAPERS: [&str; 5] = ["a4", "a3", "a2", "a1", "a0"];
/// The scale menu: Fit, then 1:N as N.
const PRINT_SCALES: [f64; 13] = [0.0, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0];

/// The Print section: paper, orientation, scale, monochrome, Print to PDF and Export DXF. Returns
/// the command and its parameters (without the path, which the save dialog gives) when asked.
pub(crate) fn print_section(app: &SolveApp, ui: &mut egui::Ui) -> Option<Change> {
    let key = egui::Id::new("drafting_print_choice");
    let mut choice = ui.data(|d| d.get_temp::<PrintChoice>(key)).unwrap_or_default();
    let mut export = None;
    crate::ui_kit::section(ui, "drafting_print", app.tr("drafting.print"), false, |ui| {
        crate::ui_kit::row(ui, app.tr("drafting.paper"), |ui| {
            let names: Vec<String> = PAPERS.iter().map(|p| p.to_uppercase()).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            crate::ui_kit::dropdown(ui, "drafting_print_paper", &mut choice.paper, &refs);
        });
        crate::ui_kit::row(ui, app.tr("drafting.orientation"), |ui| {
            let mut index = usize::from(choice.portrait);
            let names = [app.tr("drafting.landscape"), app.tr("drafting.portrait")];
            crate::ui_kit::dropdown(ui, "drafting_print_orientation", &mut index, &names);
            choice.portrait = index == 1;
        });
        crate::ui_kit::row(ui, app.tr("drafting.scale"), |ui| {
            let names: Vec<String> = PRINT_SCALES
                .iter()
                .map(|k| if *k == 0.0 { app.tr("drafting.scale_fit").to_string() } else { solidcraft_engine::cmd::drafting_print::scale_text(*k) })
                .collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            crate::ui_kit::dropdown(ui, "drafting_print_scale", &mut choice.scale, &refs);
        });
        if crate::ui_kit::checkbox_row(ui, "drafting_print_monochrome", app.tr("drafting.monochrome"), choice.monochrome) {
            choice.monochrome = !choice.monochrome;
        }
        let button = crate::ui_kit::button(ui, app.tr("drafting.print_pdf"), crate::ui_kit::Button::Normal);
        crate::scenario::publish_handle("drafting_print:pdf", button.rect.center());
        if button.clicked() {
            let mut params = json!({
                "paper": PAPERS.get(choice.paper).copied().unwrap_or("a4"),
                "orientation": if choice.portrait { "portrait" } else { "landscape" },
                "monochrome": choice.monochrome,
                "labels": {
                    "title": app.tr("drafting.field_title"),
                    "scale": app.tr("drafting.scale"),
                    "date": app.tr("drafting.field_date"),
                    "author": app.tr("drafting.field_author"),
                    "sheet": app.tr("drafting.paper"),
                },
            });
            if let Some(k) = PRINT_SCALES.get(choice.scale).filter(|k| **k > 0.0) {
                params["scale"] = json!(k);
            }
            export = Some(("drafting.export", params));
        }
        let import = crate::ui_kit::button(ui, app.tr("drafting.import_dxf"), crate::ui_kit::Button::Normal);
        crate::scenario::publish_handle("drafting_print:import_dxf", import.rect.center());
        if import.clicked() {
            export = Some(("drafting.import_dxf", json!({})));
        }
        let dxf = crate::ui_kit::button(ui, app.tr("drafting.export_dxf"), crate::ui_kit::Button::Normal);
        crate::scenario::publish_handle("drafting_print:dxf", dxf.rect.center());
        if dxf.clicked() {
            export = Some(("drafting.export_dxf", json!({})));
        }
    });
    ui.data_mut(|d| d.insert_temp(key, choice));
    export
}
