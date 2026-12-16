use cubex_core::{
    Outcome, Puzzle, Session,
    assembly::{Assembly, SolvedRule},
};
use cubex_format::load;

// Split a box across X. R rotates one half, x rotates both around an offset axis.
const BOX: &str = r#"{
  "version":1,
  "parts":[{"surface":[{"min":[-1,-1,-1],"max":[1,1,1],"stickers":[0,1,2,3,4,5]}],
    "cuts":[{"normal":[1,0,0]}]}],
  "turns":[
    {"axis":[1,0,0],"min":0,"max":null,"degrees":{"R":90,"R'":-90,"R2":180}},
    {"axis":[1,0,0],"min":null,"max":null,"degrees":{"X":90}},
    {"axis":[1,0,0],"pivot":[0,1,0],"min":null,"max":null,"degrees":{"x":90}}
  ]
}"#;

fn play(p: &Assembly, action: &str) -> Assembly {
    p.attempt(&action.to_owned()).unwrap()
}

fn solved(p: &Assembly, rule: SolvedRule) -> bool {
    p.clone().with_solved_rule(rule).unwrap().is_solved()
}

#[test]
fn whole_rotation_and_its_translation_require_a_common_pose() {
    let p = load(BOX).unwrap();
    let x = play(&p, "x");
    assert!(!x.is_solved());
    assert!(solved(&x, SolvedRule::Rigid));
    assert!(!solved(&play(&x, "R"), SolvedRule::Rigid));
    assert!(!solved(&x, SolvedRule::ColorPattern));
    assert!(solved(&x, SolvedRule::ColorDirections));
}

#[test]
fn color_permutation_must_apply_to_every_slot_and_event() {
    let p = load(BOX).unwrap();
    let x = play(&p, "X");
    assert!(solved(&x, SolvedRule::ColorPattern));
    assert!(!solved(&x, SolvedRule::Pattern));
    let mut session = Session::new(x.with_solved_rule(SolvedRule::ColorPattern).unwrap());
    assert!(!session.play("R".into()).solved);
    let blocked = session.play("unknown".into());
    assert_eq!(blocked.outcome, Outcome::Blocked);
    assert!(!blocked.solved);
    assert!(session.play("R'".into()).solved);
}

#[test]
fn a_symmetric_sticker_and_identical_parts_may_swap() {
    let json = BOX.replace("[0,1,2,3,4,5]", "[0,1,2,2,2,2]").replace(
        r#""normal":[1,0,0]"#,
        r#""normal":[0,1,0]},{"normal":[1,0,0]"#,
    );
    let p = load(&json).unwrap();
    let swapped = play(&p, "R2");
    assert!(!swapped.is_solved());
    assert!(solved(&swapped, SolvedRule::Pattern));
    // A quarter turn rotates the dividing line on the end face.
    let quarter = play(&p, "R");
    assert!(!solved(&quarter, SolvedRule::Pattern));
    assert!(!solved(&quarter, SolvedRule::ColorPattern));
}

#[test]
fn opposite_normals_are_optional_and_plane_rules_consider_color() {
    let p = load(BOX).unwrap();
    assert!(solved(&p, SolvedRule::MonochromePlanes));
    assert!(!solved(&p, SolvedRule::DistinctColors));
    let half = play(&p, "R2");
    assert!(!solved(&half, SolvedRule::ColorDirections));
    assert!(solved(&half, SolvedRule::ColorAxes));
    assert!(!solved(&half, SolvedRule::MonochromePlanes));
    assert!(solved(&half, SolvedRule::DistinctColors));
    let quarter = play(&p, "R");
    assert!(!solved(&quarter, SolvedRule::ColorAxes));
    assert!(solved(&quarter, SolvedRule::DirectionsOrPlaneCount(6)));
    assert!(solved(&p, SolvedRule::DirectionsOrPlaneCount(7)));
}

#[test]
fn mirror_cube_distinguishes_parallel_planes_at_different_offsets() {
    let json = BOX
        .replace("[0,1,2,3,4,5]", "[0,0,0,0,0,0]")
        .replace("[1,1,1]", "[1,1,1.25]")
        .replace(
            r#""version":1"#,
            r#""version":1,"solved":{"plane_count":6}"#,
        );
    let p = load(&json).unwrap();
    assert!(p.is_solved());
    let r = play(&p, "R");
    assert!(!r.is_solved());
    assert!(play(&r, "R'").is_solved());
    assert!(play(&p, "x").is_solved());
    assert!(load(&json.replace("count\":6", "count\":0")).is_err());
    assert!(load(&json.replace("[0,0,0,0,0,0]", "[null,null,null,null,null,null]")).is_err());
}

#[test]
fn pattern_tracks_the_moving_axis_frame() {
    let json = r#"{
      "version":1, "solved":"pattern",
      "parts":[{"surface":[{"min":[-1,-1,-1],"max":[1,1,1],"stickers":[0,1,2,3,4,5]}],
        "cuts":[{"normal":[1,0,0]}]}],
      "axes":[{"normal":[1,0,0],"pivot":[0,0.25,0],"distances":[0],"follow_layer":1,
        "stops":[[0,90,180,270],[0,90,180,270]]}],
      "selections":{"R":{"axis":0,"layers":[1],"degrees":90},
                    "L":{"axis":0,"layers":[0],"degrees":90}}
    }"#;
    let p = load(json).unwrap();
    let r = play(&p, "R");
    assert!(!r.is_solved());
    let both = play(&r, "L");
    assert!(both.is_solved());
    assert!(!both.is_home());
    assert!(both.solved().is_home());
}

#[test]
fn center_spin_can_be_ignored_without_relaxing_other_parts() {
    let p = load(BOX)
        .unwrap()
        .with_unmarked_center(1, glam::DVec3::X)
        .unwrap();
    let spun = play(&p, "R");
    assert!(spun.is_solved());
    assert!(!spun.is_home());
    assert!(!play(&spun, "X").is_solved());
    assert!(spun.with_solved_rule(SolvedRule::Pattern).is_err());
}

#[test]
fn coincident_colors_still_require_one_global_permutation() {
    let model = r#"{
      "version":1,
      "parts":[{"surface":[
        {"min":[-1,-1,-1],"max":[1,1,1],"stickers":[0,1,2,3,4,5]},
        {"min":[-1,-1,-1],"max":[1,1,1],"stickers":[6,6,6,6,6,6]}]}],
      "turns":[
        {"axis":[1,0,0],"min":null,"max":null,"degrees":{"X":90}},
        {"axis":[1,0,0],"pivot":[0,1,0],"min":null,"max":null,"degrees":{"x":90}}
      ]
    }"#;
    let p = load(model).unwrap();
    assert!(solved(&p, SolvedRule::Pattern));
    let x = play(&p, "X");
    assert!(solved(&x, SolvedRule::ColorPattern));
    assert!(!solved(&x, SolvedRule::Pattern));
    assert!(!solved(&play(&p, "x"), SolvedRule::ColorPattern));
}
