use cubex_core::{Puzzle, assembly::Builder, geometry::Solid};
use cubex_format::load;
use glam::DVec3 as V;

const STOCK: &str = r#"{
  "version":1,
  "builder":[
    {"add":{"min":[-1,-1,-1],"max":[1,1,1],"stickers":[0,1,2,3,4,5]}},
    "split_by_axes",
    {"hide_layers":{"axis":0,"layers":[0]}},
    {"turn":{"axis":0,"layers":[1],"degrees":90}},
    {"cut":{"normal":[0,1,0],"point":[0,0.25,0],"stickers":[6,7]}},
    {"undo":1},
    "show_all"
  ],
  "axes":[{"normal":[1,0,0],"distances":[0],"stops":[[0,90,180,270],[0,90,180,270]]}],
  "selections":{"R":{"axis":0,"layers":[1],"degrees":90},
                "R'":{"axis":0,"layers":[1],"degrees":-90}}
}"#;

#[test]
fn undo_returns_both_daughters_with_their_new_cut() {
    let p = load(STOCK).unwrap();
    assert!(p.is_home());
    let solids = p.observe();
    assert_eq!(solids.len(), 3);
    assert_eq!(solids[0].0.len(), 6);
    for (s, color, normal) in [(&solids[1], 6, -V::Z), (&solids[2], 7, V::Z)] {
        let face = s.0.last().unwrap();
        assert_eq!(face.sticker, Some(color));
        assert!(face.normal.distance(normal) < 1e-9);
        assert!(face.vertices.iter().all(|p| (p.z + 0.25).abs() < 1e-9));
    }
    assert_eq!(p.preview("R").unwrap(), [1, 2]);
    let m = p.attempt(&"R".into()).unwrap();
    assert!(!m.is_solved());
    assert!(m.attempt(&"R'".into()).unwrap().is_home());
}

#[test]
fn moving_frame_changes_axis_cuts_and_resets_after_undo() {
    let s = STOCK
        .replace(r#""distances":[0]"#, r#""follow_layer":1,"distances":[0]"#)
        .replace(
            r#""cut":{"normal":[0,1,0],"point":[0,0.25,0]"#,
            r#""cut_axis":{"axis":1,"plane":0"#,
        )
        .replace(
            r#"[0,90,180,270]]}]"#,
            r#"[0,90,180,270]]},
          {"normal":[0,1,0],"distances":[0.25],"stops":[[0,180],[0,180]]}]"#,
        )
        .replace(r#""split_by_axes""#, r#"{"cut_axis":{"axis":0,"plane":0}}"#);
    let p = load(&s).unwrap();
    let solids = p.observe();
    let cap = solids[1].0.last().unwrap();
    assert!(cap.normal.distance(V::Y) < 1e-9);
    assert!(cap.vertices.iter().all(|p| (p.y - 0.25).abs() < 1e-9));
}

#[test]
fn hidden_stock_survives_removal_and_shared_boundaries_match_both() {
    let mut b = Builder::default();
    b.add(Solid::cube(1.)).unwrap();
    b.cut(V::ZERO, V::X, Default::default(), [None; 2]).unwrap();
    b.hide_where(|s| s.contains(-V::X));
    assert_eq!(b.visible().count(), 1);
    b.remove_where(|s| s.contains(V::ZERO));
    b.invert_visibility();
    assert_eq!(b.visible().count(), 1);
    assert!(b.visible().next().unwrap().contains(-V::X));
    assert_eq!(b.finish().unwrap().0.len(), 1);
}

#[test]
fn macro_snapping_and_excess_undo_leave_the_same_cut() {
    let json = STOCK
        .replace(r#""degrees":90}},"#, r#""degrees":87,"snap":true}},"#)
        .replace(r#""undo":1"#, r#""undo_up_to":3"#);
    let p = load(&json).unwrap();
    assert_eq!(p.observe(), load(STOCK).unwrap().observe());
}

#[test]
fn hidden_pieces_remain_mechanical_until_removed() {
    let json = STOCK.replace("show_all", "remove_visible");
    let puzzle = load(&json).unwrap();
    assert!(puzzle.observe().is_empty());
    assert_eq!(
        puzzle.preview("R"),
        Err(cubex_core::assembly::Block::EmptyLayer)
    );
    assert_eq!(
        load(&json.replace(r#""remove_visible""#, r#""remove_visible","show_all""#))
            .unwrap()
            .observe()
            .len(),
        1
    );
}

#[test]
fn bad_commands_fail_before_play() {
    for (key, replacement) in [
        ("90}", "45}"),
        (r#"undo":1"#, r#"undo":2"#),
        (r#"layers":[0]"#, r#"layers":[9]"#),
        ("show_all", "unknown"),
        (r#"normal":[0,1,0]"#, r#"normal":[0,0,0]"#),
    ] {
        assert!(load(&STOCK.replace(key, replacement)).is_err(), "{key}");
    }
}
