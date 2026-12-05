use serde_json::json;

use super::{
    DraftingEditParams, DraftingLayerAddParams, DraftingLayerAssignParams, DraftingLayerCurrentParams, DraftingLayerRemoveParams,
    DraftingLayerSetParams, DraftingLayersParams, DraftingLayersResult, DraftingSketchResult, DraftingStartParams, DraftingTo3dParams,
    DraftingTo3dResult,
};
use crate::Session;
use crate::schema::tests::{assert_keys, assert_strict_keeps_todays_errors, conforms};
use crate::schema::{ParamCheck, input_schema_for, output_schema_for};

#[test]
fn schemas_and_the_key_check_agree() {
    assert_keys(input_schema_for::<DraftingStartParams>(), &["name"]);
    assert_keys(input_schema_for::<DraftingEditParams>(), &[]);
    assert_keys(input_schema_for::<DraftingTo3dParams>(), &[]);
    assert_keys(input_schema_for::<DraftingLayersParams>(), &[]);
    assert_keys(input_schema_for::<DraftingLayerAddParams>(), &["color", "current", "linetype", "name", "weight"]);
    assert_keys(input_schema_for::<DraftingLayerSetParams>(), &["color", "linetype", "locked", "name", "rename", "visible", "weight"]);
    assert_keys(input_schema_for::<DraftingLayerRemoveParams>(), &["name", "to"]);
    assert_keys(input_schema_for::<DraftingLayerCurrentParams>(), &["name"]);
    assert_keys(input_schema_for::<DraftingLayerAssignParams>(), &["curves", "layer"]);
}

#[test]
fn strict_keeps_todays_errors() {
    assert_strict_keeps_todays_errors(&[("drafting.start", json!({"name": 7})), ("drafting.edit", json!({})), ("drafting.to_3d", json!({}))]);
}

#[test]
fn replies_match_their_schemas() {
    let mut s = Session { param_check: ParamCheck::Warn, ..Session::default() };
    let run = |s: &mut Session, id: &str, p: serde_json::Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
    let sketch = output_schema_for::<DraftingSketchResult>();
    let sketch = sketch.as_value();
    let r = run(&mut s, "drafting.start", json!({"name": "Plan", "unknown": 1}));
    assert!(conforms(sketch, sketch, &r), "{r} doesn't match {sketch}");
    assert!(r["param_warnings"].as_array().is_some_and(|w| !w.is_empty()), "{r}");
    run(&mut s, "sketch.finish", json!({}));
    let r = run(&mut s, "drafting.edit", json!({}));
    assert!(conforms(sketch, sketch, &r), "{r} doesn't match {sketch}");
    let to_3d = output_schema_for::<DraftingTo3dResult>();
    let to_3d = to_3d.as_value();
    s.param_check = ParamCheck::Strict;
    let layers = output_schema_for::<DraftingLayersResult>();
    let layers = layers.as_value();
    for (id, p) in [
        ("drafting.layer.add", json!({"name": "Osie", "color": "#ff0000", "linetype": "dashdot", "weight": 0.25, "current": true})),
        ("drafting.layer.set", json!({"name": "Osie", "visible": false, "color": null})),
        ("drafting.layer.current", json!({"name": "0"})),
        ("drafting.layers", json!({})),
        ("drafting.layer.remove", json!({"name": "Osie"})),
    ] {
        let r = run(&mut s, id, p);
        assert!(conforms(layers, layers, &r), "{id}: {r} doesn't match {layers}");
    }
    let r = run(&mut s, "drafting.to_3d", json!({}));
    assert!(conforms(to_3d, to_3d, &r), "{r} doesn't match {to_3d}");
}
