use cubex::{Board, board, cubes};
use cubex_core::Puzzle;

#[test]
fn gallery_puzzles_load_and_reverse_every_scramble_move() {
    let entries = board::twistylab_entries();
    assert_eq!(entries.len(), 45);
    let specs = cubes();
    for entry in entries {
        let spec = specs
            .iter()
            .find(|spec| spec.id == format!("twistylab-{}", entry.gallery))
            .expect("gallery spec");
        assert!(!spec.name.is_empty());
    }
    let start = board::BUILTIN_CUBES + board::catalog_entries().len();
    for offset in 0..entries.len() {
        let board = std::panic::catch_unwind(|| Board::load(start + offset))
            .unwrap_or_else(|_| panic!("load {}", entries[offset].name));
        assert!(!board.observe().is_empty(), "{}", entries[offset].name);
        assert!(board.is_solved(), "{}", entries[offset].name);
        let moves = board.scramble_options();
        assert!(!moves.is_empty(), "{}", entries[offset].name);
        let mut verified = 0usize;
        for name in moves {
            let Some(moved) = board.attempt(&name) else {
                continue;
            };
            let inverse = if let Some(base) = name.strip_suffix('\'') {
                base.to_owned()
            } else {
                format!("{name}'")
            };
            let back = moved
                .attempt(&inverse)
                .unwrap_or_else(|| panic!("{} cannot reverse {name}", entries[offset].name));
            assert!(
                back.is_solved(),
                "{} did not solve after {name}",
                entries[offset].name
            );
            verified += 1;
        }
        assert!(verified > 0, "{} has no opening move", entries[offset].name);
    }
}
