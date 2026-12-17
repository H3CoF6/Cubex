use cubex_core::{Puzzle, Session, assembly::Assembly};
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
    #[serde(default)]
    palette: Vec<String>,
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
        let mut unplayable = 0;
        let mut left_goal = 0;
        let mut multi_step = 0;
        'models: for entry in catalog.puzzles {
            let Some(definition) = entry.definition else {
                continue;
            };
            let actions: Vec<_> = definition.move_names().map(str::to_owned).collect();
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
                let conflict = puzzle
                    .conflicting_color()
                    .and_then(|i| entry.palette.get(i))
                    .map(|rgb| format!(" (#{rgb} faces multiple directions)"))
                    .unwrap_or_default();
                eprintln!("initially unsolved: {}{conflict}", entry.source);
            }
            let mut moved = false;
            let mut left = false;
            for face in actions.iter().filter(|name| !name.ends_with('\'')) {
                if let Some(next) = puzzle.attempt(face) {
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
                    if puzzle.invariant_color_directions() {
                        eprintln!(
                            "invariant direction goal (each color on one part): {}",
                            entry.source
                        );
                        continue;
                    }
                    // Some shapes require several turns before any color splits.
                    let mut budget = 5000;
                    let mut path = vec![];
                    if (1..=4)
                        .any(|depth| find_exit(&puzzle, &actions, &mut budget, &mut path, depth))
                    {
                        let mut check = Session::new(puzzle);
                        for name in &path {
                            check.play(name.clone());
                        }
                        for name in path.iter().rev() {
                            let inverse = name
                                .strip_suffix('\'')
                                .map(str::to_owned)
                                .unwrap_or_else(|| format!("{name}'"));
                            if check.play(inverse).outcome != cubex_core::Outcome::Applied {
                                eprintln!("{}: cannot reverse {}", entry.source, path.join(" "));
                                invalid += 1;
                                continue 'models;
                            }
                        }
                        if !check.puzzle().is_home() || !check.is_solved() {
                            eprintln!("{}: failed round trip {}", entry.source, path.join(" "));
                            invalid += 1;
                            continue 'models;
                        }
                        multi_step += 1;
                        eprintln!(
                            "additional verified path: {} {}",
                            entry.source,
                            path.join(" ")
                        );
                    } else {
                        eprintln!(
                            "no exit found within four moves and 5000 attempts: {}",
                            entry.source
                        );
                    }
                }
            } else {
                unplayable += 1;
                eprintln!("no verified opening: {}", entry.source);
            }
        }
        println!(
            "{count} models loaded, {reversed} round trips, {unplayable} unplayable, {left_goal} openings left the solved state, {multi_step} additional paths verified"
        );
        if invalid > 0 {
            return Err(format!("{invalid} invalid models").into());
        }
    }
    Ok(())
}

fn find_exit(
    p: &Assembly,
    actions: &[String],
    budget: &mut usize,
    path: &mut Vec<String>,
    depth: usize,
) -> bool {
    if depth == 0 {
        return false;
    }
    for name in actions {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let Some(next) = p.attempt(name) else {
            continue;
        };
        path.push(name.clone());
        if !next.is_solved() || find_exit(&next, actions, budget, path, depth - 1) {
            return true;
        }
        path.pop();
    }
    false
}
