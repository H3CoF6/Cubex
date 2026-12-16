use cubex_core::{
    Puzzle,
    mechanism::{Block, Definition, TurnRule},
};

#[test]
fn a_bandage_follows_the_moving_slots_including_carried_centers() {
    let mut def = Definition {
        goal: ["a", "b", "c", "d"].map(String::from).into(),
        bandages: vec![vec![0, 1]],
        ..Definition::default()
    };
    for (name, layer) in [
        ("swing", vec![(0, 0), (1, 2), (2, 1)]),
        ("side", vec![(2, 3), (3, 2)]),
        ("split", vec![(1, 3), (3, 1)]),
    ] {
        def.turns.insert(
            name.into(),
            TurnRule {
                layer: layer.into_iter().collect(),
                track: None,
            },
        );
    }
    let home = def.build().unwrap();
    assert_eq!(home.preview(&home.named("split")), Err(Block::Bandage));
    assert!(home.preview(&home.named("side")).is_ok());
    let moved = home.attempt(&home.named("swing")).unwrap();
    assert_eq!(moved.preview(&moved.named("side")), Err(Block::Bandage));
    assert!(moved.preview(&moved.named("split")).is_ok());
    let snapshot = moved.observe();
    assert!(
        home.clone()
            .restore(snapshot.clone(), Some(vec![vec![0, 1]]))
            .is_err()
    );
    let loaded = home.restore(snapshot, Some(vec![vec![0, 2]])).unwrap();
    assert_eq!(loaded.preview(&loaded.named("side")), Err(Block::Bandage));
    assert!(loaded.attempt(&loaded.named("swing")).unwrap().is_solved());
}
