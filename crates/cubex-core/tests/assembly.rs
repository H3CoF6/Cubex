use cubex_core::{
    Outcome, Puzzle, Session,
    assembly::{Assembly, Block, LayerTurn, Part},
    geometry::Solid,
};
use glam::{DQuat, DVec3 as V};
use std::{
    collections::BTreeMap,
    f64::consts::{FRAC_PI_2, PI},
};

fn cube(center: V, radius: f64) -> Solid {
    let mut s = Solid::cube(radius);
    for f in &mut s.0 {
        for v in &mut f.vertices {
            *v += center;
        }
    }
    s
}

fn piece(center: V, radius: f64) -> Part {
    let s = cube(center, radius);
    Part {
        logical: vec![s.clone()],
        surface: vec![s.clone()],
        collision: vec![s],
    }
}

fn turn(angle: f64) -> LayerTurn {
    LayerTurn {
        pivot: V::ZERO,
        axis: V::Z,
        min: 0.,
        max: f64::INFINITY,
        angle,
    }
}

#[test]
fn aligned_seam_slides_but_a_bridge_blocks() {
    let moves = BTreeMap::from([("T".into(), turn(FRAC_PI_2))]);
    let mut top = piece(V::Z * 0.5, 0.5);
    let bottom = piece(-V::Z * 0.5, 0.5);
    top.logical.push(bottom.logical[0].clone());
    let glued = Assembly::new(vec![top], moves.clone()).unwrap();
    assert_eq!(glued.preview("T"), Err(Block::Straddles { part: 0 }));
    let cut = Assembly::new(vec![piece(V::ZERO, 0.5)], moves.clone()).unwrap();
    assert_eq!(cut.preview("T"), Err(Block::Straddles { part: 0 }));
    let mut session =
        Session::new(Assembly::new(vec![piece(V::Z * 0.5, 0.5), bottom], moves).unwrap());
    for i in 1..=4 {
        assert_eq!(session.play("T".into()).outcome, Outcome::Applied);
        assert_eq!(session.is_solved(), i == 4);
    }
}

#[test]
fn narrow_obstacles_between_clear_endpoints() {
    let mut rotor = piece(V::X + V::Z * 0.1, 0.01);
    rotor.collision.push(cube(V::X, 0.00001));
    let obstacle = |angle: f64| {
        let p = DQuat::from_rotation_z(angle) * V::X;
        let mut part = piece(p - V::Z * 0.1, 0.01);
        part.collision.push(cube(p, 0.00001));
        part
    };
    let parts = vec![rotor, obstacle(1.21), obstacle(0.12345)];
    let puzzle = Assembly::new(
        parts,
        BTreeMap::from([("+".into(), turn(PI)), ("-".into(), turn(-PI))]),
    )
    .unwrap();
    let Err(Block::Contact {
        moving: 0,
        fixed: 2,
        angle,
    }) = puzzle.preview("+")
    else {
        panic!("missed first contact")
    };
    assert!((0.12341..0.12345).contains(&angle));
    let before = puzzle.observe();
    let mut session = Session::new(puzzle);
    assert_eq!(session.play("+".into()).outcome, Outcome::Blocked);
    assert_eq!(session.observe(), before);
    assert_eq!(session.play("-".into()).outcome, Outcome::Applied);
    assert_eq!(session.play("+".into()).outcome, Outcome::Applied);
    assert!(session.is_solved());
}

#[test]
fn oblique_offset_axis_and_negative_contact_angle() {
    let pivot = V::new(1., -3., 1.5);
    let axis = V::new(1., 1., 1.);
    let target = DQuat::from_axis_angle(axis.normalize(), -0.71) * V::X;
    let mut a = piece(pivot + V::X, 0.01);
    let mut b = piece(pivot - axis, 0.01);
    b.collision.push(cube(pivot + target, 0.01));
    a.surface[0] = cube(pivot + V::X, 0.2);
    let turns = [("A", 1.), ("B", -1.)].map(|(n, angle)| {
        (
            n.into(),
            LayerTurn {
                axis,
                pivot,
                ..turn(angle)
            },
        )
    });
    let puzzle = Assembly::new(vec![a, b], turns.into()).unwrap();
    let Err(Block::Contact { angle, .. }) = puzzle.preview("B") else {
        panic!("missed contact")
    };
    assert!((-0.71..-0.6).contains(&angle));
    let moved = puzzle.attempt(&"A".into()).unwrap();
    let expected = pivot + DQuat::from_axis_angle(axis.normalize(), 1.) * V::X;
    assert!(moved.observe()[0].center().distance(expected) < 1e-10);
    assert!(moved.attempt(&"B".into()).unwrap().is_solved());
}
