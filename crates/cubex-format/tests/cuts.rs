use cubex_core::Puzzle;
use cubex_format::load;
use glam::DVec3 as V;

const TETRA: &str = r#"{
  "version":1,
  "parts":[{
    "surface":[{
      "vertices":[[1,1,1],[-1,-1,1],[-1,1,-1],[1,-1,-1]],
      "faces":[[0,1,2],[0,1,3],[0,2,3],[1,2,3]],
      "stickers":[0,1,2,3]
    }],
    "cuts":[{"normal":[1,1,1],"stickers":[4,5]}]
  }],
  "turns":[{"axis":[1,1,1],"min":0,"max":null,"degrees":{"T":120}}]
}"#;

#[test]
fn tilted_tetrahedron_cut_creates_two_independent_closed_parts() {
    let puzzle = load(TETRA).unwrap();
    let solids = puzzle.observe();
    assert_eq!(solids.len(), 2);
    for (i, s) in solids.iter().enumerate() {
        let cap = s.0.last().unwrap();
        assert_eq!(cap.sticker, Some(4 + i));
        assert_eq!(cap.vertices.len(), 3);
        assert!(cap.vertices.iter().all(|v| v.dot(V::ONE).abs() < 1e-9));
        for face in &s.0 {
            let a = face.vertices[0];
            assert!((a - s.center()).dot(face.normal) > 0.);
            for bc in face.vertices[1..].windows(2) {
                assert!((bc[0] - a).cross(bc[1] - a).dot(face.normal) > 0.);
            }
        }
    }
    assert_eq!(puzzle.preview("T").unwrap(), [1]);
    let next = puzzle.attempt(&"T".into()).unwrap();
    assert!(!next.is_solved());
    assert_eq!(next.observe()[0], solids[0]);
    assert!(
        next.attempt(&"T".into())
            .unwrap()
            .attempt(&"T".into())
            .unwrap()
            .is_solved()
    );
}

#[test]
fn ordered_trims_discard_whole_pieces_and_leave_tangent_faces_intact() {
    let json = r#"{
      "version":1,
      "parts":[{"surface":[{"min":[-1,-1,-1],"max":[1,1,1]}],
        "cuts":[
          {"normal":[1,0,0]},
          {"normal":[1,0,0],"keep":"positive","stickers":[9,9]},
          {"normal":[2,0,0],"point":[0.5,0,0],"keep":"negative","stickers":[8,7]},
          {"normal":[0,1,0]}
        ],"remove_bare":true}],
      "turns":[{"axis":[0,1,0],"min":null,"max":0,"degrees":{"L":90}}]
    }"#;
    let pieces = load(json).unwrap().observe();
    assert_eq!(pieces.len(), 2);
    for piece in pieces {
        assert_eq!(
            piece.0.iter().filter_map(|f| f.sticker).collect::<Vec<_>>(),
            [8]
        );
        assert!((piece.center().x - 0.25).abs() < 1e-9);
    }
    let bare = json.replace("[8,7]", "[null,null]");
    assert!(load(&bare).is_err());
    assert_eq!(
        load(&bare.replace("true", "false"))
            .unwrap()
            .observe()
            .len(),
        2
    );
}

#[test]
fn rejects_malformed_geometry_and_ambiguous_cuts() {
    for (from, to) in [
        ("[0,1,2]", "[0,1,4]"),
        ("[0,1,2]", "[0,1,1]"),
        ("[0,1,2],", ""),
        ("[0,1,2,3]", "[0,1,2]"),
        ("[0,1,2]", "[0,1,2,3]"),
        ("[1,1,1],[-1", "[-1,-1,1],[-1"),
        (r#""normal":[1,1,1]"#, r#""normal":[0,0,0]"#),
        (r#""cuts":"#, r#""logical":[],"cuts":"#),
        (r#""max":null,"#, ""),
    ] {
        assert!(load(&TETRA.replace(from, to)).is_err(), "{from} => {to}");
    }
}
