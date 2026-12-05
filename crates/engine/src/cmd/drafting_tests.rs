//! MadCAD 2D drawings: starting one, keeping its sketch open, saving it and turning it into a 3D
//! design.

use serde_json::{Value, json};
use solidcraft_doc::Document;

use super::{NAMESPACE, drafting_sketch, is_drafting};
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

fn drawing() -> (Session, u64) {
    let mut s = Session::default();
    let r = run(&mut s, "drafting.start", json!({}));
    assert_eq!(r["created"], json!(true));
    let sketch = r["sketch"].as_u64().unwrap();
    (s, sketch)
}

#[test]
fn start_makes_one_open_sketch_on_xy_and_marks_the_design() {
    let (s, sketch) = drawing();
    assert!(is_drafting(&s.doc));
    assert_eq!(drafting_sketch(&s.doc), Some(sketch));
    assert_eq!(s.active_sketch, Some(sketch));
    assert_eq!(s.doc.features.len(), 1);
    assert_eq!(s.doc.features[0].name, "Drawing");
    assert_eq!(s.doc.metadata.get(NAMESPACE).unwrap()["drafting"]["sketch"], json!(sketch));
}

#[test]
fn start_is_one_undo_step() {
    let (mut s, _) = drawing();
    run(&mut s, "edit.undo", json!({}));
    assert!(!is_drafting(&s.doc));
    assert!(s.doc.features.is_empty());
    run(&mut s, "edit.redo", json!({}));
    assert!(is_drafting(&s.doc));
    assert_eq!(s.doc.features.len(), 1);
}

#[test]
fn start_takes_a_name_and_refuses_bad_ones() {
    let mut s = Session::default();
    run(&mut s, "drafting.start", json!({"name": "  Plan  "}));
    assert_eq!(s.doc.features[0].name, "Plan");
    let mut s = Session::default();
    assert!(refused(&mut s, "drafting.start", json!({"name": 7})).contains("`name` must be text"));
    assert!(refused(&mut s, "drafting.start", json!({"name": "x".repeat(201)})).contains("longer than"));
    assert!(s.doc.features.is_empty() && !is_drafting(&s.doc));
}

#[test]
fn start_needs_a_blank_design_and_only_once() {
    let mut s = Session::default();
    run(&mut s, "solid.box", json!({"length": 10, "width": 10, "height": 10}));
    assert!(refused(&mut s, "drafting.start", json!({})).contains("blank design"));
    assert!(!is_drafting(&s.doc));
    let (mut s, _) = drawing();
    assert!(refused(&mut s, "drafting.start", json!({})).contains("already a 2D drawing"));
}

#[test]
fn edit_reopens_the_sketch_after_finish_without_an_undo_step() {
    let (mut s, sketch) = drawing();
    run(&mut s, "sketch.line", json!({"points": [[0, 0], [40, 0]]}));
    run(&mut s, "sketch.finish", json!({}));
    assert_eq!(s.active_sketch, None);
    let undo = s.undo.len();
    let r = run(&mut s, "drafting.edit", json!({}));
    assert_eq!((r["sketch"].as_u64(), r["created"].as_bool()), (Some(sketch), Some(false)));
    assert_eq!(s.active_sketch, Some(sketch));
    assert_eq!(s.undo.len(), undo, "opening the sketch changes nothing to undo");
    // Already open: nothing to do.
    let r = run(&mut s, "drafting.edit", json!({}));
    assert_eq!(r["created"], json!(false));
}

#[test]
fn edit_makes_a_deleted_sketch_again() {
    let (mut s, sketch) = drawing();
    run(&mut s, "sketch.finish", json!({}));
    run(&mut s, "timeline.delete", json!({"feature": sketch}));
    assert!(s.doc.features.is_empty());
    assert!(is_drafting(&s.doc), "deleting the sketch keeps the drawing");
    let r = run(&mut s, "drafting.edit", json!({}));
    assert_eq!(r["created"], json!(true));
    let again = r["sketch"].as_u64().unwrap();
    assert_eq!(s.active_sketch, Some(again));
    assert_eq!(drafting_sketch(&s.doc), Some(again));
    assert_eq!(s.doc.metadata.get(NAMESPACE).unwrap()["drafting"]["sketch"], json!(again));
}

#[test]
fn edit_and_to_3d_refuse_an_ordinary_design() {
    let mut s = Session::default();
    assert!(refused(&mut s, "drafting.edit", json!({})).contains("not a 2D drawing"));
    assert!(refused(&mut s, "drafting.to_3d", json!({})).contains("not a 2D drawing"));
}

#[test]
fn to_3d_keeps_the_sketch_and_other_madcad_data_and_undoes() {
    let (mut s, sketch) = drawing();
    run(&mut s, "sketch.line", json!({"points": [[0, 0], [40, 0]]}));
    // Another entry of MadCAD's own stays when the drawing note goes.
    let mut ours = s.doc.metadata.get(NAMESPACE).unwrap().clone();
    ours["other"] = json!(1);
    run(&mut s, "document.metadata.set", json!({"key": NAMESPACE, "value": ours}));
    let r = run(&mut s, "drafting.to_3d", json!({}));
    assert_eq!(r["drafting"], json!(false));
    assert!(!is_drafting(&s.doc));
    assert_eq!(s.doc.metadata.get(NAMESPACE), Some(&json!({"other": 1})));
    assert!(s.doc.features.iter().any(|f| f.id == sketch));
    run(&mut s, "edit.undo", json!({}));
    assert!(is_drafting(&s.doc));
}

#[test]
fn to_3d_removes_madcads_key_when_nothing_else_is_under_it() {
    let (mut s, _) = drawing();
    run(&mut s, "drafting.to_3d", json!({}));
    assert_eq!(s.doc.metadata.get(NAMESPACE), None);
}

#[test]
fn a_drawing_survives_saving_and_opening() {
    let (mut s, sketch) = drawing();
    run(&mut s, "sketch.line", json!({"points": [[0, 0], [40, 0]]}));
    let doc = Document::from_json(&s.doc.to_json()).unwrap();
    assert!(is_drafting(&doc));
    assert_eq!(drafting_sketch(&doc), Some(sketch));
}

#[test]
fn a_hostile_note_is_no_drawing_and_never_panics() {
    for note in [json!(null), json!(7), json!("x"), json!([1]), json!({"drafting": 3}), json!({"drafting": {"sketch": "a"}})] {
        let mut s = Session::default();
        let _ = s.execute("document.metadata.set", &json!({"key": NAMESPACE, "value": note}));
        let _ = s.execute("drafting.edit", &json!({}));
        let _ = s.execute("drafting.to_3d", &json!({}));
        let _ = drafting_sketch(&s.doc);
    }
    // A note naming no sketch, on a design with none, makes one.
    let mut s = Session::default();
    run(&mut s, "document.metadata.set", json!({"key": NAMESPACE, "value": {"drafting": {"sketch": 999}}}));
    let r = run(&mut s, "drafting.edit", json!({}));
    assert_eq!(r["created"], json!(true));
}
