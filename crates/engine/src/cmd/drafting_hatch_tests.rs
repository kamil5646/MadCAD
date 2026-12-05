//! Hatches and settings of MadCAD 2D drawings.

use serde_json::{Value, json};
use solidcraft_geom::{Loop2, Region2, Vec2};

use super::{HatchPattern, drawing_hatch_lines, hatch_lines, hatches, reference_dimensions};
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

fn drawing_with_square() -> Session {
    let mut s = Session::default();
    run(&mut s, "drafting.start", json!({}));
    run(&mut s, "sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [30, 30]}));
    s
}

fn lines_now(s: &Session) -> Vec<(super::DraftingHatch, Vec<(Vec2, Vec2)>)> {
    let id = super::drafting_sketch(&s.doc).unwrap();
    let profiles = s.world_state().sketch(id).map(|ss| ss.profiles.clone()).unwrap_or_default();
    drawing_hatch_lines(&s.doc, &profiles)
}

fn total_length(lines: &[(Vec2, Vec2)]) -> f64 {
    lines.iter().map(|(a, b)| a.dist(*b)).sum()
}

#[test]
fn horizontal_lines_fill_a_square_exactly() {
    let square =
        Region2 { outer: Loop2::polygon(&[Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)]), holes: vec![] };
    let lines = hatch_lines(&square, HatchPattern::Lines, 0.0, 1.0);
    assert_eq!(lines.len(), 10, "rows at 0.5, 1.5 … 9.5");
    assert!((total_length(&lines) - 100.0).abs() < 1e-6, "area / spacing = 100");
    let cross = hatch_lines(&square, HatchPattern::Cross, 0.0, 1.0);
    assert!((total_length(&cross) - 200.0).abs() < 1e-6);
    // At 45° the length is still about area / spacing.
    let diag = hatch_lines(&square, HatchPattern::Lines, 45.0, 0.5);
    assert!((total_length(&diag) - 200.0).abs() < 2.0, "{}", total_length(&diag));
}

#[test]
fn holes_stay_empty() {
    let outer = Loop2::polygon(&[Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)]);
    let hole = Loop2::polygon(&[Vec2::new(3.0, 3.0), Vec2::new(7.0, 3.0), Vec2::new(7.0, 7.0), Vec2::new(3.0, 7.0)]).reversed();
    let ring = Region2 { outer, holes: vec![hole] };
    let lines = hatch_lines(&ring, HatchPattern::Lines, 0.0, 1.0);
    assert!((total_length(&lines) - 84.0).abs() < 1e-6, "(100 - 16) / 1: {}", total_length(&lines));
    for (a, b) in &lines {
        let mid = (*a + *b) * 0.5;
        assert!(!(mid.x > 3.0 && mid.x < 7.0 && mid.y > 3.0 && mid.y < 7.0), "a line crosses the hole at {mid:?}");
    }
}

#[test]
fn a_hatch_fills_its_area_follows_edits_and_is_one_undo_step() {
    let mut s = drawing_with_square();
    let undo = s.undo.len();
    let r = run(&mut s, "drafting.hatch.add", json!({"at": [10, 10], "spacing": 2, "angle": 0}));
    assert_eq!(r["created"], json!("h1"));
    assert_eq!(s.undo.len(), undo + 1);
    let drawn = lines_now(&s);
    assert_eq!(drawn.len(), 1);
    assert!((total_length(&drawn[0].1) - 450.0).abs() < 1e-3, "900 / 2: {}", total_length(&drawn[0].1));
    run(&mut s, "edit.undo", json!({}));
    assert!(hatches(&s.doc).is_empty());
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(hatches(&s.doc).len(), 1);
    // Delete the square's sides: the hatch stays, drawing nothing until an area is back.
    let sk = super::drafting_sketch(&s.doc).unwrap();
    let curves: Vec<String> = s.doc.sketch(sk).unwrap().curves.iter().map(|c| c.id.clone()).collect();
    run(&mut s, "sketch.delete", json!({"entities": curves}));
    assert_eq!(hatches(&s.doc).len(), 1);
    assert!(lines_now(&s)[0].1.is_empty());
}

#[test]
fn the_smallest_area_around_the_point_is_hatched() {
    let mut s = drawing_with_square();
    run(&mut s, "sketch.rectangle.two_point", json!({"p0": [10, 10], "p1": [20, 20]}));
    run(&mut s, "drafting.hatch.add", json!({"at": [15, 15], "spacing": 1, "angle": 0}));
    let drawn = lines_now(&s);
    assert!((total_length(&drawn[0].1) - 100.0).abs() < 1e-3, "the inner square only: {}", total_length(&drawn[0].1));
}

#[test]
fn hatches_take_the_current_layer_and_are_checked() {
    let mut s = drawing_with_square();
    run(&mut s, "drafting.layer.add", json!({"name": "Kreskowanie", "current": true}));
    run(&mut s, "drafting.hatch.add", json!({"at": [5, 5], "pattern": "cross"}));
    assert_eq!(hatches(&s.doc)[0].layer, "Kreskowanie");
    assert!(refused(&mut s, "drafting.hatch.add", json!({"at": [100, 100]})).contains("no closed area"));
    assert!(refused(&mut s, "drafting.hatch.add", json!({"at": [5, 5], "spacing": 0})).contains("spacing"));
    assert!(refused(&mut s, "drafting.hatch.add", json!({"at": [5, 5], "layer": "nope"})).contains("no layer"));
    assert!(refused(&mut s, "drafting.hatch.add", json!({"at": [5, 5], "pattern": "zigzag"})).contains("unknown variant"));
    run(&mut s, "drafting.hatch.set", json!({"id": "h1", "angle": 30, "spacing": 5}));
    assert_eq!(hatches(&s.doc)[0].angle, 30.0);
    assert!(refused(&mut s, "drafting.hatch.set", json!({"id": "h9"})).contains("no hatch"));
    run(&mut s, "drafting.hatch.remove", json!({"ids": ["h1"]}));
    assert!(hatches(&s.doc).is_empty());
    assert!(refused(&mut s, "drafting.hatch.remove", json!({"ids": ["h1"]})).contains("no hatch"));
}

#[test]
fn reference_dimensions_measure_unless_given_a_value() {
    let mut s = drawing_with_square();
    assert!(!reference_dimensions(&s.doc));
    let r = run(&mut s, "drafting.settings", json!({"reference_dimensions": true}));
    assert_eq!(r["reference_dimensions"], json!(true));
    let sk = super::drafting_sketch(&s.doc).unwrap();
    let side = s.doc.sketch(sk).unwrap().curves[0].id.clone();
    run(&mut s, "sketch.dimension", json!({"entities": [side.clone()]}));
    let dims = |s: &Session| s.doc.sketch(sk).unwrap().constraints.iter().filter(|c| c.kind.is_dimension()).map(|c| c.driven).collect::<Vec<_>>();
    assert_eq!(dims(&s), vec![true], "a reference dimension");
    run(&mut s, "drafting.settings", json!({"reference_dimensions": false}));
    assert!(!reference_dimensions(&s.doc));
}

#[test]
fn a_hostile_hatch_note_never_panics_and_huge_areas_are_thinned() {
    let ns = super::super::drafting::NAMESPACE;
    let mut s = drawing_with_square();
    let mut note = s.doc.metadata.get(ns).unwrap().clone();
    note["drafting"]["hatches"] = json!([7, {"id": "x"}, {"id": "y", "at": [5, 5], "spacing": 1e-9, "angle": 0}, {"id": "z", "at": ["a", 1]}]);
    run(&mut s, "document.metadata.set", json!({"key": ns, "value": note}));
    let all = hatches(&s.doc);
    assert!(all.iter().all(|h| h.spacing >= super::MIN_SPACING));
    let drawn = lines_now(&s);
    assert!(drawn.iter().all(|(_, l)| l.len() <= super::MAX_LINES * 2));
    let _ = s.execute("drafting.hatch.set", &json!({"id": "y", "spacing": 1}));
}
