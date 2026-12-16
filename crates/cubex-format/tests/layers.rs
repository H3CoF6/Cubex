use cubex_core::{Puzzle, assembly::Block};
use cubex_format::load;
use glam::DVec3 as V;

const PUZZLE: &str = r#"{
  "version":1,
  "parts":[{"surface":[{"min":[-1,-1,-1],"max":[1,1,1]}],
    "cuts":[{"normal":[1,0,0]},{"normal":[0,1,0]},{"normal":[0,0,1]}]}],
  "axes":[
    {"normal":[1,0,0],"distances":[0],"follow_layer":1,
      "stops":[[0,90,180,270],[0,90,180,270]]},
    {"normal":[0,1,0],"pivot":[0,0,0.25],"distances":[0],
      "stops":[[0,90,180,270],[0,30,120,240]]}
  ],
  "selections":{
    "X":{"axis":0,"layers":[1],"degrees":90},
    "X'":{"axis":0,"layers":[1],"degrees":-90},
    "Y":{"axis":1,"layers":[1],"steps":1},
    "Y'":{"axis":1,"layers":[1],"steps":-1},
    "Q":{"axis":1,"layers":[1],"degrees":90}
  }
}"#;

#[test]
fn anchor_rotates_other_axes_and_pivots_and_reset_restores_them() {
    for json in [
        PUZZLE.into(),
        PUZZLE.replace("follow_layer\":1", "follow_part\":4"),
    ] {
        let p = load(&json).unwrap();
        assert!(p.plan("X").unwrap().follow);
        let x = p.attempt(&"X".into()).unwrap();
        let plan = x.plan("Y").unwrap();
        assert!(plan.axis.distance(V::Z) < 1e-9);
        assert!(plan.pivot.distance(-V::Y * 0.25) < 1e-9);
        assert_eq!(plan.moving.len(), 4);
        let y = x.attempt(&"Y".into()).unwrap();
        assert_eq!(y.solved().plan("Y").unwrap().axis, V::Y);
        assert!(
            y.attempt(&"Y'".into())
                .unwrap()
                .attempt(&"X'".into())
                .unwrap()
                .is_solved()
        );
    }
}

#[test]
fn irregular_stops_depend_on_angle_and_reject_invalid_endpoints() {
    let p = load(PUZZLE).unwrap();
    assert_eq!(p.preview("Q"), Err(Block::NoStop));
    assert!((p.plan("Y").unwrap().angle.to_degrees() - 30.).abs() < 1e-9);
    let y = p.attempt(&"Y".into()).unwrap();
    assert!((y.plan("Y").unwrap().angle.to_degrees() - 90.).abs() < 1e-9);
    let q = y.attempt(&"Q".into()).unwrap();
    assert!((q.plan("Y'").unwrap().angle.to_degrees() + 90.).abs() < 1e-9);
    assert!(
        q.attempt(&"Y'".into())
            .unwrap()
            .attempt(&"Y'".into())
            .unwrap()
            .is_solved()
    );
}

#[test]
fn moving_frame_tracks_the_opposite_angle_on_stationary_layers() {
    let json = PUZZLE
        .replace("[0,90,180,270],[0,90,180,270]", "[0,180,270],[0,45]")
        .replace("\"degrees\":90", "\"steps\":1");
    let p = load(&json).unwrap();
    let x = p.attempt(&"X".into()).unwrap();
    let xx = x.attempt(&"X".into()).unwrap();
    assert!((xx.plan("X").unwrap().angle.to_degrees() - 180.).abs() < 1e-9);
    assert!(
        xx.attempt(&"X'".into())
            .unwrap()
            .attempt(&"X'".into())
            .unwrap()
            .is_solved()
    );
}

const LINKED: &str = r#"{
  "version":1,
  "parts":[{"surface":[{"min":[0,0,0],"max":[2,1,1]}]},
           {"surface":[{"min":[2,0,0],"max":[3,1,1]}]},
           {"surface":[{"min":[3,0,0],"max":[4,1,1]}]}],
  "axes":[{"normal":[1,0,0],"distances":[1,2,3],
    "stops":[[0,90,180,270],[0,180],[0,180],[0,180]],"connected":[[1,3]]}],
  "selections":{"T":{"axis":0,"layers":[3],"steps":1},
                "B":{"axis":0,"layers":[0,3],"degrees":90}}
}"#;

#[test]
fn coupling_reaches_transitive_closure_and_uses_only_common_stops() {
    let p = load(LINKED).unwrap();
    let plan = p.plan("T").unwrap();
    assert_eq!(plan.layers, [0, 1, 3]);
    assert_eq!(plan.moving, [0, 2]);
    assert!((plan.angle.to_degrees() - 180.).abs() < 1e-9);
    assert_eq!(p.preview("B"), Err(Block::NoStop));
    let fixed = load(&LINKED.replace("[0,90,180,270]", "[]")).unwrap();
    assert_eq!(fixed.preview("T"), Err(Block::FixedLayer { layer: 0 }));
    let all = load(&LINKED.replace("[1,3]", "[1,2,3]")).unwrap();
    assert_eq!(all.preview("T"), Err(Block::WholePuzzle));
}

#[test]
fn invalid_axis_metadata_is_rejected_at_load_time() {
    for (before, after) in [
        ("[1,2,3]", "[1,1,2]"),
        ("[1,3]", "[1,4]"),
        ("[0,180]", "[180]"),
        ("\"steps\":1", "\"steps\":0"),
        ("\"steps\":1", "\"steps\":1,\"degrees\":90"),
        ("\"axis\":0", "\"axis\":1"),
    ] {
        assert!(load(&LINKED.replace(before, after)).is_err());
    }
}
