use cubex_core::{Puzzle, Session, assembly::Block};
use std::io::{self, Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let input = io::read_to_string(io::stdin().take(4 * 1024 * 1024 + 1))?;
    if args.next_if_eq("--geometry").is_some() {
        let mut puzzle = cubex_twistylab::puppet(&input)?;
        if args.next_if_eq("--solved").is_some() {
            puzzle = puzzle.solved();
        }
        for name in args {
            match puzzle.attempt(&name) {
                Some(next) => {
                    puzzle = next;
                    println!("{name}  Applied");
                }
                None => match puzzle.preview(&name).unwrap_err() {
                    Block::Contact {
                        moving,
                        fixed,
                        angle,
                    } => println!(
                        "{name}  Contact {moving} -> {fixed} at {:.3}°",
                        angle.to_degrees()
                    ),
                    other => println!("{name}  {other:?}"),
                },
            }
        }
        println!("solved = {}", puzzle.is_solved());
        return Ok(());
    }
    let mut puzzle = cubex_twistylab::import(&input)?;
    if args.next_if_eq("--solved").is_some() {
        puzzle = puzzle.solved();
    }
    let mut session = Session::new(puzzle);
    for name in args {
        let e = session.play_named(&name);
        println!("{name}  {:?}  {:?}", e.outcome, e.action.steps);
    }
    println!("solved = {}", session.is_solved());
    Ok(())
}
