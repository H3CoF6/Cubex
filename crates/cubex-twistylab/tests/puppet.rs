use cubex_core::assembly::Block as Physical;
use cubex_core::{
    Outcome::{Applied, Blocked},
    Puzzle, Session,
    mechanism::{Block, Motion},
};
use cubex_twistylab::{import, puppet};

// TwistyLab IV3ddVOhDKHn, repacked without s.x. The reference moves stay in the test.
const CODE: &str = include_str!("puppet.code");

#[test]
fn directed_half_turn_and_failed_attempts() {
    let solved = import(CODE).unwrap().solved();
    assert!(solved.is_solved());
    assert_eq!(solved.preview(&solved.named("R")), Err(Block::Bandage));
    let after_u = solved.attempt(&solved.named("u")).unwrap();
    assert!(after_u.preview(&after_u.named("R")).is_ok());
    assert!(matches!(
        after_u.preview(&after_u.named("R'")),
        Err(Block::Collision { .. })
    ));
    let mut live = Session::new(after_u.clone());
    let wrong_way = Motion {
        name: "R2".into(),
        steps: Some(8),
    };
    assert_eq!(live.play(wrong_way).outcome, Blocked);
    assert_eq!(live.play_named("R'").outcome, Blocked);
    assert_eq!(live.observe(), after_u.observe());
    let e = live.play_named("R2");
    assert_eq!(e.outcome, Applied);
    assert_eq!(e.action.steps, Some(-8));
    let mut quarter = Session::new(after_u.clone());
    for _ in 0..2 {
        assert_eq!(quarter.play_named("R").outcome, Applied);
    }
    assert_eq!(live.observe(), quarter.observe());
    let mut replay = Session::new(after_u);
    for e in live.events() {
        assert_eq!(replay.play(e.action.clone()), e);
    }
    assert_eq!(replay.observe(), live.observe());
}

#[test]
fn reference_solve_from_snapshot() {
    let mut session = Session::new(import(CODE).unwrap());
    assert!(!session.is_solved());

    for name in SOLVE.split_whitespace() {
        assert_eq!(session.play_named(name).outcome, Applied, "{name}");
    }
    assert_eq!(session.events().len(), 33);
    assert!(session.is_solved());
    let mut replay = Session::new(import(CODE).unwrap());
    for e in session.events() {
        assert_eq!(replay.play(e.action.clone()), e);
    }
    assert!(replay.is_solved());
}

const SOLVE: &str =
    "u' F' u f r u f r2 F2 U' F U2 r' F2 u' R2 u' R' f' U R U' R' f R u2 F u f' R' f2 U' f'";
#[test]
fn geometry_matches_every_directed_move_along_the_solve() {
    let mut assembly = puppet(CODE).unwrap();
    let mut reference = import(CODE).unwrap();
    for (step, name) in SOLVE.split_whitespace().chain([""]).enumerate() {
        assert_eq!(assembly.is_solved(), reference.is_solved());
        for base in ['R', 'U', 'F', 'r', 'u', 'f'] {
            for (suffix, steps) in [("", -4), ("'", 4), ("2", -8), ("2'", 8)] {
                let notation = format!("{base}{suffix}");
                let action = Motion {
                    name: if steps == 8 {
                        format!("{base}2")
                    } else {
                        notation.clone()
                    },
                    steps: Some(steps),
                };
                let expected = reference.preview(&action);
                let got = assembly.preview(&notation);
                if matches!(got, Err(Physical::Contact { .. })) {
                    let trace = assembly.trace(&notation).unwrap();
                    let quarter = format!("{base}{}", if steps > 0 { "'" } else { "" });
                    let prefix = assembly.plan(&quarter).ok().map(|p| (quarter, p.angle));
                    assert_eq!(trace.stop, prefix, "after {step} moves, {notation}");
                }
                assert!(
                    matches!(
                        (&expected, &got),
                        (Ok(_), Ok(_))
                            | (Err(Block::Bandage), Err(Physical::Straddles { .. }))
                            | (Err(Block::Collision { .. }), Err(Physical::Contact { .. }))
                    ),
                    "after {step} moves, {notation}: {expected:?} vs {got:?}"
                );
            }
        }
        if name.is_empty() {
            break;
        }
        let action = reference.named(name);
        let key = if action.steps == Some(8) {
            format!("{name}'")
        } else {
            name.into()
        };
        reference = reference.attempt(&action).unwrap();
        assembly = assembly.attempt(&key).unwrap();
    }
    assert!(assembly.is_solved());
}

#[test]
fn directed_contact_at_and_between_stops() {
    let home = puppet(CODE).unwrap().solved();
    let u = home.attempt(&"u".into()).unwrap();
    let uf = u.attempt(&"f".into()).unwrap();
    let early = uf.trace("u'").unwrap();
    assert!(
        matches!(early.contact, Some(Physical::Contact { angle, .. })
        if (angle.to_degrees() - 31.367).abs() < 0.001)
    );
    assert!(early.stop.is_none());
    let ufr = uf.attempt(&"r".into()).unwrap();
    for (name, stop) in [("r2", "r"), ("r2'", "r'"), ("F2", "F")] {
        let trace = ufr.trace(name).unwrap();
        assert!(trace.contact.is_some());
        assert_eq!(
            trace.stop,
            Some((stop.into(), ufr.plan(stop).unwrap().angle))
        );
        assert!(ufr.attempt(&name.into()).is_none());
    }
}

#[test]
fn puppet_surface_and_directional_collision() {
    let home = puppet(CODE).unwrap().solved();
    let parts = home.observe();
    assert_eq!(parts.len(), 20);
    let mut tiles = [0; 6];
    let mut covered = [0; 6];
    for f in parts.iter().flat_map(|p| &p.0) {
        if let Some(i) = f.sticker {
            let depth = f.normal.dot(f.vertices[0]);
            if depth == 1.5 && f.normal.element_sum() < 0. {
                covered[i] += 1;
            } else {
                tiles[i] += 1;
            }
        }
    }
    assert_eq!(tiles, [16; 6]);
    assert_eq!(covered, [0, 5, 5, 0, 5, 0]);
    let puzzle = home.attempt(&"u".into()).unwrap();
    assert!(puzzle.preview("R").is_ok());
    assert!(puzzle.preview("R2").is_ok());
    let Err(Physical::Contact { angle, .. }) = puzzle.preview("R'") else {
        panic!("expected a collision")
    };
    assert!((0.0..std::f64::consts::FRAC_PI_2).contains(&angle));
    assert!(
        matches!(puzzle.preview("R2'"),Err(Physical::Contact{angle:a,..}) if (angle-a).abs()<1e-9)
    );
}
