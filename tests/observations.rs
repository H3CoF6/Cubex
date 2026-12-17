use cubex::{
    Board,
    observation::{Command::*, Table},
};
use cubex_core::Puzzle;
use tiny_skia::Pixmap;

#[test]
fn blocked_grips_are_visible_without_forecasting_the_outcome() {
    let mut t = Table::new("puppet", 256, &["u".into()]).unwrap();
    let start = t.apply(Look).unwrap();
    let goal = t.apply(Reference).unwrap();
    assert_ne!(start.png, goal.png);
    let controls = t.apply(Controls).unwrap();
    assert!(
        controls.receipt["axes"]["R"]
            .as_array()
            .unwrap()
            .contains(&"R'".into())
    );
    let grip = t.apply(Grip { name: "R'".into() }).unwrap();
    assert_eq!(
        grip.receipt,
        serde_json::json!({"move":"R'","solved":false,"direction":"ccw","degrees":90.})
    );
    let blocked = t.apply(Turn { name: "R'".into() }).unwrap();
    assert_eq!(blocked.receipt["outcome"], "blocked");
    assert_eq!(blocked.png, start.png);
    let moved = t.apply(Turn { name: "R".into() }).unwrap();
    assert_eq!(moved.receipt["outcome"], "applied");
    assert_ne!(moved.png, start.png);
    assert_eq!(t.apply(Turn { name: "R'".into() }).unwrap().png, start.png);
    assert_eq!(t.apply(Turn { name: "u'".into() }).unwrap().png, goal.png);
}

#[test]
fn wide_and_narrow_masks_cut_the_same_sticker_at_different_heights() {
    let mut t = Table::new("puppet", 512, &["u".into()]).unwrap();
    t.apply(Along { name: "F".into() }).unwrap();
    let mut red = |name: &str| {
        let image = t.apply(Grip { name: name.into() }).unwrap();
        let pixels = Pixmap::decode_png(&image.png).unwrap();
        // Front of upper block, just below the U plane. Same physical
        // sticker, inside the wide band, outside the narrow one.
        pixels.pixel(218, 244).unwrap().red()
    };
    assert!(red("u") > 2 * red("U"));
}

#[test]
fn camera_changes_are_reversible_and_bad_commands_leave_the_view_intact() {
    let mut t = Table::new("megaminx", 256, &[]).unwrap();
    let start = t.apply(Look).unwrap().png;
    assert_ne!(start, t.apply(Opposite).unwrap().png);
    assert_eq!(start, t.apply(Opposite).unwrap().png);
    let face = t
        .apply(Along {
            name: "A0L2".into(),
        })
        .unwrap()
        .png;
    assert_ne!(face, start);
    let zoom = t
        .apply(Zoom {
            x: 0.5,
            y: 0.5,
            factor: 2.,
        })
        .unwrap()
        .png;
    assert_ne!(face, zoom);
    assert!(
        t.apply(Turn {
            name: "bogus".into()
        })
        .is_err()
    );
    assert!(
        t.apply(Zoom {
            x: -0.5,
            y: 0.5,
            factor: 2.
        })
        .is_err()
    );
    assert_eq!(zoom, t.apply(Look).unwrap().png);
    assert_eq!(start, t.apply(ResetView).unwrap().png);
    assert_ne!(
        start,
        t.apply(Orbit {
            yaw: 29.,
            pitch: 10.
        })
        .unwrap()
        .png
    );
}

#[test]
fn bagua_axes_follow_the_frame_even_when_a_turn_is_blocked() {
    let board = Board::load(3);
    let initial = board.grips();
    let moved = board.attempt(&"A0L1".to_string()).unwrap();
    let current = moved.grips();
    assert_eq!(
        initial.keys().collect::<Vec<_>>(),
        current.keys().collect::<Vec<_>>()
    );
    assert!(current["A2L2"].axis.distance(initial["A2L2"].axis) > 0.5);
    assert!(
        current["A2L2"]
            .axis
            .distance(moved.frame() * initial["A2L2"].axis)
            < 1e-9
    );
    for (name, g) in &current {
        if let Ok(p) = moved.plan(name) {
            assert!(g.axis.distance(p.axis) < 1e-9);
            assert!(g.pivot.distance(p.pivot) < 1e-9);
        }
    }
}
