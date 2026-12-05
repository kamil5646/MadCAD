//! MadCAD 2D drawings in the window: the ribbon, the view and the sketch kept open.

use serde_json::json;

use crate::SolveApp;

fn app() -> SolveApp {
    SolveApp::new(solidcraft_engine::Session::default(), crate::Services::default())
}

fn drawing() -> SolveApp {
    let mut a = app();
    crate::drafting::new_drawing(&mut a, "preferred");
    assert!(crate::drafting::active(&a), "New 2D Drawing makes a drawing");
    a
}

fn finish_ids(a: &SolveApp) -> Vec<&'static str> {
    let mut cmds: Vec<_> = solidcraft_engine::command_specs().into_iter().filter(|c| c.tab == "SKETCH" && c.panel == "FINISH SKETCH").collect();
    crate::drafting::panel_filter(a, "SKETCH", "FINISH SKETCH", &mut cmds);
    cmds.iter().map(|c| c.id).collect()
}

#[test]
fn a_new_drawing_has_its_sketch_open_and_only_the_sketch_tab() {
    let a = drawing();
    assert!(a.session.active_sketch.is_some());
    assert_eq!(a.ui.tab, "SKETCH");
    assert_eq!(crate::workspace::visible_tabs(&a), vec!["SKETCH"]);
    assert_eq!(crate::navigation_bar::canvas_caps(&a), crate::navigation::NavCaps { orbit: false, pick: true }, "a drawing never turns");
}

#[test]
fn the_finish_panel_offers_convert_in_a_drawing_and_never_elsewhere() {
    let a = drawing();
    let ids = finish_ids(&a);
    assert!(ids.contains(&"drafting.to_3d"));
    for leaves in ["sketch.finish", "sketch.cancel", "sketch.finish_auto_constrain"] {
        assert!(!ids.contains(&leaves), "{leaves} would leave the drawing");
    }
    let mut b = app();
    b.run("sketch.create", json!({"plane": "XY"})).unwrap();
    let ids = finish_ids(&b);
    assert!(ids.contains(&"sketch.finish") && !ids.contains(&"drafting.to_3d"));
}

#[test]
fn the_sketch_opens_again_after_finish_and_undo() {
    let mut a = drawing();
    let ctx = crate::fonts::test_context();
    a.run("sketch.line", json!({"points": [[0, 0], [30, 0]]})).unwrap();
    a.run("sketch.finish", json!({})).unwrap();
    assert!(a.session.active_sketch.is_none());
    crate::drafting::tick(&mut a, &ctx);
    assert!(a.session.active_sketch.is_some(), "the drawing's sketch is open again");
    // Undo back to the blank design: no drawing any more, nothing to open.
    while !a.session.undo.is_empty() {
        a.run("edit.undo", json!({})).unwrap();
    }
    crate::drafting::tick(&mut a, &ctx);
    assert!(!crate::drafting::active(&a));
}

#[test]
fn convert_to_3d_brings_the_other_tabs_back_and_keeps_the_sketch() {
    let mut a = drawing();
    a.run("sketch.line", json!({"points": [[0, 0], [30, 0]]})).unwrap();
    a.run("drafting.to_3d", json!({})).unwrap();
    assert!(!crate::drafting::active(&a));
    assert!(crate::workspace::visible_tabs(&a).len() > 1);
    assert_eq!(crate::navigation_bar::canvas_caps(&a), crate::navigation::NavCaps::MODEL);
    assert_eq!(a.session.doc.features.len(), 1);
}

#[test]
fn a_new_drawing_takes_a_tab_of_its_own_beside_a_design() {
    let mut a = app();
    a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
    crate::drafting::new_drawing(&mut a, "mm");
    assert!(crate::drafting::active(&a));
    assert_eq!(a.docs.count(), 2, "the box design stays in its own tab");
    assert_eq!(a.session.doc.units, "mm");
}

#[test]
fn finishing_from_the_window_keeps_a_drawings_sketch_open() {
    let mut a = drawing();
    a.finish_sketch();
    assert!(a.session.active_sketch.is_some(), "Esc twice or the menus leave the drawing open");
    let mut h = crate::scenario::Harness::new();
    crate::drafting::new_drawing(&mut h.app, "preferred");
    h.frames(3);
    assert!(crate::scenario::rect_of("sketch_palette:finish").is_none(), "the palette has no Finish Sketch");
}

#[test]
fn hidden_and_locked_layers_block_picking_and_looks_follow_layers() {
    let mut a = drawing();
    let r = a.run("sketch.line", json!({"points": [[0, 0], [30, 0]]})).unwrap();
    let line = r["created"]["curves"][0].as_str().unwrap().to_string();
    a.run("drafting.layer.add", json!({"name": "Osie", "color": "#ff0000", "linetype": "dashdot", "weight": 0.5})).unwrap();
    a.run("drafting.layer.assign", json!({"curves": [line.clone()], "layer": "Osie"})).unwrap();
    let looks = crate::drafting::looks(&a).unwrap();
    let look = looks.of(&line);
    assert_eq!(look.rgb(), Some([255, 0, 0]));
    assert_eq!(crate::drafting::dash_mode(look), Some(2));
    assert!(crate::drafting::stroke_width(look).unwrap() > 2.0);
    assert!(crate::drafting::blocked_curves(&a).is_empty());
    a.run("drafting.layer.set", json!({"name": "Osie", "locked": true})).unwrap();
    assert!(crate::drafting::blocked_curves(&a).contains(&line));
    a.run("drafting.layer.set", json!({"name": "Osie", "locked": false, "visible": false})).unwrap();
    assert!(crate::drafting::blocked_curves(&a).contains(&line));
    // Not a drawing: no looks, nothing blocked.
    let b = app();
    assert!(crate::drafting::looks(&b).is_none() && crate::drafting::blocked_curves(&b).is_empty());
}

#[test]
fn the_palette_lists_layers_and_new_layer_makes_a_current_one() {
    let mut h = crate::scenario::Harness::new();
    crate::drafting::new_drawing(&mut h.app, "preferred");
    h.frames(3);
    assert!(crate::scenario::handle_at("drafting_layer:0").is_some(), "layer 0 is listed");
    let add = crate::scenario::handle_at("drafting_layers:add").expect("New Layer button");
    h.call("ui.click", json!({"x": add.x, "y": add.y}));
    h.frames(3);
    let layers = solidcraft_engine::cmd::drafting_layers::layers(&h.app.session.doc);
    assert_eq!(layers.len(), 2);
    assert_eq!(solidcraft_engine::cmd::drafting_layers::current_layer(&h.app.session.doc), layers[1].name);
    // A click on layer 0 makes it current again.
    let zero = crate::scenario::handle_at("drafting_layer:0").unwrap();
    h.call("ui.click", json!({"x": zero.x, "y": zero.y}));
    h.frames(2);
    assert_eq!(solidcraft_engine::cmd::drafting_layers::current_layer(&h.app.session.doc), "0");
}
