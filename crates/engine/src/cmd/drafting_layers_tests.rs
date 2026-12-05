//! Layers of MadCAD 2D drawings: adding and changing them, where new curves go, what Trim keeps,
//! deleting layers and curves, saving, Undo and hostile notes.

use serde_json::{Value, json};
use solidcraft_doc::Document;

use super::{DEFAULT_LAYER, current_layer, curve_layers, layers};
use crate::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} {p}: {e}"),
    }
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    match s.execute(id, &p) {
        Ok(v) => panic!("{id} {p} should be refused, returned {v}"),
        Err(e) => e.to_string(),
    }
}

fn drawing() -> Session {
    let mut s = Session::default();
    run(&mut s, "drafting.start", json!({}));
    s
}

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> String {
    let r = run(s, "sketch.line", json!({"points": [a, b]}));
    r["created"]["curves"][0].as_str().unwrap().to_string()
}

fn layer_of(s: &Session, curve: &str) -> String {
    curve_layers(&s.doc).get(curve).cloned().unwrap_or_else(|| DEFAULT_LAYER.into())
}

#[test]
fn a_new_drawing_has_layer_0_only_and_stores_nothing_for_it() {
    let mut s = drawing();
    let names: Vec<_> = layers(&s.doc).into_iter().map(|l| l.name).collect();
    assert_eq!(names, vec!["0"]);
    assert_eq!(current_layer(&s.doc), "0");
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    assert_eq!(layer_of(&s, &l), "0");
    let note = &s.doc.metadata.get(super::super::drafting::NAMESPACE).unwrap()["drafting"];
    assert!(note.get("layers").is_none() && note.get("members").is_none() && note.get("current").is_none(), "{note}");
}

#[test]
fn new_curves_go_to_the_current_layer_in_the_same_undo_step() {
    let mut s = drawing();
    run(&mut s, "drafting.layer.add", json!({"name": "Osie", "color": "#ff0000", "linetype": "dashdot", "weight": 0.25, "current": true}));
    assert_eq!(current_layer(&s.doc), "Osie");
    let undo = s.undo.len();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    assert_eq!(layer_of(&s, &l), "Osie");
    assert_eq!(s.undo.len(), undo + 1, "drawing a line on a layer is one step");
    run(&mut s, "edit.undo", json!({}));
    assert!(curve_layers(&s.doc).is_empty(), "Undo takes the line and its layer away");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(layer_of(&s, &l), "Osie");
    // Back to 0: later curves are on 0.
    run(&mut s, "drafting.layer.current", json!({"name": "0"}));
    let m = line(&mut s, [0.0, 5.0], [10.0, 5.0]);
    assert_eq!(layer_of(&s, &m), "0");
}

#[test]
fn a_rectangle_puts_all_its_sides_on_the_current_layer() {
    let mut s = drawing();
    run(&mut s, "drafting.layer.add", json!({"name": "Obrys", "current": true}));
    let r = run(&mut s, "sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [20, 10]}));
    for side in r["curves"].as_array().unwrap() {
        assert_eq!(layer_of(&s, side.as_str().unwrap()), "Obrys");
    }
}

#[test]
fn trimmed_pieces_keep_the_layer_of_the_curve_they_came_from() {
    let mut s = drawing();
    run(&mut s, "drafting.layer.add", json!({"name": "Ukryte"}));
    let long = line(&mut s, [0.0, 0.0], [30.0, 0.0]);
    let _cross = line(&mut s, [15.0, -5.0], [15.0, 5.0]);
    run(&mut s, "drafting.layer.assign", json!({"curves": [long], "layer": "Ukryte"}));
    // The current layer is 0, but the pieces of the long line stay hidden-line layer.
    let r = run(&mut s, "sketch.break", json!({"curve": long, "points": [[15, 0]]}));
    let pieces = r["created"]["curves"].as_array().cloned().unwrap_or_default();
    assert!(!pieces.is_empty(), "{r}");
    for piece in &pieces {
        assert_eq!(layer_of(&s, piece.as_str().unwrap()), "Ukryte", "{r}");
    }
}

#[test]
fn assign_rename_and_remove_move_curves_with_them() {
    let mut s = drawing();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let b = line(&mut s, [0.0, 5.0], [10.0, 5.0]);
    run(&mut s, "drafting.layer.add", json!({"name": "A"}));
    run(&mut s, "drafting.layer.add", json!({"name": "B"}));
    let r = run(&mut s, "drafting.layer.assign", json!({"curves": [a.clone(), b.clone()], "layer": "A"}));
    assert_eq!(r["layers"][1]["curves"], json!(2), "{r}");
    run(&mut s, "drafting.layer.set", json!({"name": "A", "rename": "Wymiary"}));
    assert_eq!(layer_of(&s, &a), "Wymiary");
    run(&mut s, "drafting.layer.current", json!({"name": "Wymiary"}));
    run(&mut s, "drafting.layer.remove", json!({"name": "Wymiary", "to": "B"}));
    assert_eq!(layer_of(&s, &a), "B");
    assert_eq!(layer_of(&s, &b), "B");
    assert_eq!(current_layer(&s.doc), "0", "the current layer went: back to 0");
    run(&mut s, "drafting.layer.assign", json!({"curves": [a.clone()], "layer": "0"}));
    assert_eq!(layer_of(&s, &a), "0");
}

#[test]
fn deleted_curves_leave_their_layer() {
    let mut s = drawing();
    run(&mut s, "drafting.layer.add", json!({"name": "A", "current": true}));
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let b = line(&mut s, [0.0, 5.0], [10.0, 5.0]);
    run(&mut s, "sketch.delete", json!({"entities": [a.clone()]}));
    assert!(!curve_layers(&s.doc).contains_key(&a), "a deleted curve is no longer listed on its layer");
    assert_eq!(layer_of(&s, &b), "A");
}

#[test]
fn layer_changes_are_checked_and_layer_0_stays() {
    let mut s = drawing();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    assert!(refused(&mut s, "drafting.layer.add", json!({"name": "0"})).contains("already a layer"));
    assert!(refused(&mut s, "drafting.layer.add", json!({"name": " x"})).contains("leading or trailing"));
    assert!(refused(&mut s, "drafting.layer.add", json!({"name": ""})).contains("1 to 64"));
    assert!(refused(&mut s, "drafting.layer.add", json!({"name": "x".repeat(65)})).contains("1 to 64"));
    assert!(refused(&mut s, "drafting.layer.add", json!({"name": "A", "color": "red"})).contains("#rrggbb"));
    assert!(refused(&mut s, "drafting.layer.add", json!({"name": "A", "weight": 3})).contains("0 to 2"));
    assert!(refused(&mut s, "drafting.layer.add", json!({"name": "A", "linetype": "wavy"})).contains("unknown variant"));
    assert!(refused(&mut s, "drafting.layer.set", json!({"name": "0", "rename": "Zero"})).contains("can't be renamed"));
    assert!(refused(&mut s, "drafting.layer.remove", json!({"name": "0"})).contains("can't be deleted"));
    assert!(refused(&mut s, "drafting.layer.current", json!({"name": "nope"})).contains("no layer"));
    assert!(refused(&mut s, "drafting.layer.assign", json!({"curves": ["zz9"], "layer": "0"})).contains("no curve"));
    assert!(refused(&mut s, "drafting.layer.assign", json!({"curves": [], "layer": "0"})).contains("no curve"));
    assert!(refused(&mut s, "drafting.layer.assign", json!({"curves": [l], "layer": "nope"})).contains("no layer"));
    // Layer 0's look can change and is then saved.
    run(&mut s, "drafting.layer.set", json!({"name": "0", "color": "#00ff00", "weight": 0.5}));
    assert_eq!(layers(&s.doc)[0].color.as_deref(), Some("#00ff00"));
    run(&mut s, "drafting.layer.set", json!({"name": "0", "color": null}));
    assert_eq!(layers(&s.doc)[0].color, None);
}

#[test]
fn hide_and_lock_are_kept_and_a_drawing_survives_saving() {
    let mut s = drawing();
    run(&mut s, "drafting.layer.add", json!({"name": "Pomocnicze", "current": true}));
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    run(&mut s, "drafting.layer.set", json!({"name": "Pomocnicze", "visible": false, "locked": true}));
    let doc = Document::from_json(&s.doc.to_json()).unwrap();
    let saved = layers(&doc);
    assert_eq!(saved.len(), 2);
    assert!(!saved[1].visible && saved[1].locked);
    assert_eq!(curve_layers(&doc).get(&l).map(String::as_str), Some("Pomocnicze"));
    assert_eq!(current_layer(&doc), "Pomocnicze");
}

#[test]
fn layer_commands_need_a_drawing() {
    let mut s = Session::default();
    for (id, p) in [("drafting.layers", json!({})), ("drafting.layer.add", json!({"name": "A"}))] {
        assert!(refused(&mut s, id, p).contains("not a 2D drawing"));
    }
}

#[test]
fn a_hostile_note_reads_as_layer_0_and_never_panics() {
    let ns = super::super::drafting::NAMESPACE;
    for layers_value in
        [json!(7), json!([1, "x", {"name": 3}, {"name": ""}, {"name": "A", "weight": 99, "color": "zzz"}, {"name": "A"}]), json!({"x": 1})]
    {
        let mut s = drawing();
        line(&mut s, [0.0, 0.0], [10.0, 0.0]);
        let mut note = s.doc.metadata.get(ns).unwrap().clone();
        note["drafting"]["layers"] = layers_value;
        note["drafting"]["members"] = json!({"A": [1, "l1"], "ghost": ["l1"], "0": ["l1"]});
        note["drafting"]["current"] = json!(["bad"]);
        run(&mut s, "document.metadata.set", json!({"key": ns, "value": note}));
        let all = layers(&s.doc);
        assert_eq!(all[0].name, "0");
        assert!(all.iter().all(|l| l.weight <= 2.0 && l.rgb().is_some() == l.color.is_some()));
        assert_eq!(current_layer(&s.doc), "0");
        let _ = s.execute("drafting.layers", &json!({}));
        let _ = s.execute("drafting.layer.add", &json!({"name": "B", "current": true}));
        let _ = s.execute("sketch.line", &json!({"points": [[0, 1], [5, 1]]}));
    }
}

#[test]
fn mirrored_copies_keep_their_sources_layer_not_the_current_one() {
    let mut s = drawing();
    run(&mut s, "drafting.layer.add", json!({"name": "Obrys"}));
    run(&mut s, "drafting.layer.add", json!({"name": "Inna", "current": true}));
    let a = line(&mut s, [5.0, 0.0], [10.0, 5.0]);
    run(&mut s, "drafting.layer.assign", json!({"curves": [a.clone()], "layer": "Obrys"}));
    let r = run(&mut s, "sketch.mirror", json!({"entities": [a], "line": "y"}));
    let copies = r["created"]["curves"].as_array().cloned().unwrap_or_default();
    assert!(!copies.is_empty(), "{r}");
    for c in copies {
        assert_eq!(layer_of(&s, c.as_str().unwrap()), "Obrys");
    }
}

#[test]
fn the_scene_draws_layers_in_their_colour_and_leaves_hidden_ones_out() {
    use solidcraft_render::Rgb;
    let mut s = drawing();
    line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    run(&mut s, "drafting.layer.add", json!({"name": "Czerwona", "color": "#ff0000", "weight": 0.5, "current": true}));
    line(&mut s, [0.0, 5.0], [10.0, 5.0]);
    let cam = solidcraft_render::Camera::default();
    let lines = |s: &Session| crate::view::scene(s, &cam).lines;
    let red = lines(&s).iter().filter(|l| l.color == Rgb(255, 0, 0)).count();
    assert_eq!(red, 1, "the red layer's line is red");
    let total = lines(&s).len();
    run(&mut s, "drafting.layer.set", json!({"name": "Czerwona", "visible": false}));
    assert_eq!(lines(&s).len(), total - 1, "a hidden layer's line is not drawn");
    assert!(lines(&s).iter().all(|l| l.color != Rgb(255, 0, 0)));
}

const LAYERED_DXF: &str = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nOsie\n62\n1\n6\nCENTER\n0\nLAYER\n2\nUkryte\n62\n-5\n6\nHIDDEN\n0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nOsie\n10\n0\n20\n0\n11\n10\n21\n0\n0\nCIRCLE\n8\nObrys\n10\n5\n20\n5\n40\n2\n0\nLINE\n8\nUkryte\n10\n0\n20\n3\n11\n10\n21\n3\n0\nLINE\n8\n0\n10\n0\n20\n8\n11\n10\n21\n8\n0\nENDSEC\n0\nEOF\n";

#[test]
fn a_dxf_comes_in_on_its_own_layers_in_one_step() {
    let mut s = drawing();
    let undo = s.undo.len();
    let r = run(&mut s, "drafting.import_dxf", json!({"text": LAYERED_DXF}));
    assert_eq!(r["curves"], json!(4), "{r}");
    assert_eq!(s.undo.len(), undo + 1, "one undo step");
    let all = layers(&s.doc);
    let get = |n: &str| all.iter().find(|l| l.name == n).cloned().unwrap_or_else(|| panic!("no layer {n}: {all:?}"));
    assert_eq!(get("Osie").color.as_deref(), Some("#ff0000"));
    assert_eq!(get("Osie").linetype, super::LayerLinetype::Dashdot);
    assert_eq!(get("Ukryte").linetype, super::LayerLinetype::Dashed);
    assert!(!get("Ukryte").visible, "a layer that is off in the file comes in hidden");
    assert_eq!(get("Obrys").color, None, "a layer missing from the table gets the sketch's colours");
    let members = curve_layers(&s.doc);
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for l in members.values() {
        *counts.entry(l.as_str()).or_default() += 1;
    }
    assert_eq!(counts, [("Obrys", 1), ("Osie", 1), ("Ukryte", 1)].into_iter().collect(), "the 0 layer's line stays unlisted");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(layers(&s.doc).len(), 1, "Undo takes the layers away too");
}

#[test]
fn importing_a_dxf_needs_the_drawing_open_and_something_to_read() {
    let mut s = drawing();
    run(&mut s, "sketch.finish", json!({}));
    assert!(refused(&mut s, "drafting.import_dxf", json!({"text": LAYERED_DXF})).contains("open the drawing"));
    let mut s = drawing();
    assert!(refused(&mut s, "drafting.import_dxf", json!({})).contains("`path` or `text`"));
    assert!(refused(&mut s, "drafting.import_dxf", json!({"text": "0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n"})).contains("no entities"));
}
