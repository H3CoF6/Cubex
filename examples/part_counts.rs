use cubex::{Board, cubes};

/// Print the piece count of every bundled puzzle as a JSON array.
fn main() {
    let specs = cubes();
    eprintln!("counting {} puzzles", specs.len());
    let counts: Vec<usize> = specs
        .iter()
        .enumerate()
        .map(|(i, _)| {
            if i % 500 == 0 {
                eprintln!("{i}");
            }
            Board::load(i).part_count()
        })
        .collect();
    println!("{}", serde_json::to_string(&counts).unwrap());
}
