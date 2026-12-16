use cubex_core::{Puzzle, Session};
use cubex_format::Definition;
use serde::Deserialize;

#[derive(Deserialize)]
struct Catalog {
    schema: u32,
    puzzles: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    source: String,
    definition: Option<Definition>,
    geometry_skip: Option<String>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("expected catalog file")?;
    let catalog: Catalog = serde_json::from_slice(&std::fs::read(path)?)?;
    if catalog.schema != 1 {
        return Err("unknown catalog version".into());
    }
    if let Some(source) = args.next() {
        let entry = catalog
            .puzzles
            .into_iter()
            .find(|e| e.source == source)
            .ok_or("unknown puzzle")?;
        let definition = entry.definition.ok_or_else(|| {
            entry
                .geometry_skip
                .unwrap_or_else(|| "metadata only".into())
        })?;
        let puzzle = definition.build()?;
        println!("{} solids", puzzle.observe().len());
        let mut session = Session::new(puzzle);
        for action in args {
            let event = session.play(action);
            println!(
                "{}  {:?}  solved = {}",
                event.action, event.outcome, event.solved
            );
        }
        println!("solved = {}", session.is_solved());
    } else {
        let mut count = 0;
        let mut reversed = 0;
        let mut invalid = 0;
        let mut left_goal = 0;
        'models: for entry in catalog.puzzles {
            let Some(definition) = entry.definition else {
                continue;
            };
            let candidates: Vec<_> = definition
                .move_names()
                .filter(|s| !s.ends_with('\''))
                .map(str::to_owned)
                .collect();
            let puzzle = match definition.build() {
                Ok(puzzle) => puzzle,
                Err(e) => {
                    eprintln!("{}: {e}", entry.source);
                    invalid += 1;
                    continue;
                }
            };
            count += 1;
            let initial = puzzle.is_solved();
            if !initial {
                eprintln!("initially unsolved: {}", entry.source);
            }
            let mut moved = false;
            let mut left = false;
            for face in candidates {
                if let Some(next) = puzzle.attempt(&face) {
                    left = initial && !next.is_solved();
                    if !next
                        .attempt(&format!("{face}'"))
                        .is_some_and(|p| p.is_home() && p.is_solved() == initial)
                    {
                        eprintln!("{}: cannot reverse {face}", entry.source);
                        invalid += 1;
                        continue 'models;
                    }
                    moved = true;
                    // An opening can spin an unmarked center or preserve the pattern.
                    if left || !initial {
                        break;
                    }
                }
            }
            if moved {
                reversed += 1;
                left_goal += usize::from(left);
                if initial && !left {
                    eprintln!("all tested openings preserve goal: {}", entry.source);
                }
            } else {
                invalid += 1;
                eprintln!("no verified opening: {}", entry.source);
            }
        }
        println!(
            "{count} models loaded, {reversed} round trips, {left_goal} openings left the solved state"
        );
        if invalid > 0 {
            return Err(format!("{invalid} invalid models").into());
        }
    }
    Ok(())
}
