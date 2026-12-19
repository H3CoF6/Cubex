//! Compare a whole-surface summary with two opposite views. Offline only.
//! Run with cargo run --example surface_summary -- INDEX NEW_DIRECTORY [MOVES...]
use cubex::{
    Board,
    observation::{Command, Table},
};
use cubex_core::Puzzle;
use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let index = args.next().ok_or("missing catalog index")?.parse()?;
    let dir = PathBuf::from(args.next().ok_or("missing output directory")?);
    let reference = Board::load(index);
    let mut board = reference.clone();
    let moves: Vec<_> = args.collect();
    if moves.is_empty() {
        println!("Options: {:?}", board.scramble_options());
    }
    for name in moves {
        board = board
            .attempt(&name)
            .ok_or_else(|| format!("blocked or unknown {name}"))?;
    }
    // Quantize only for display. Plane offsets are measured along outward normals.
    let mut groups = BTreeMap::new();
    for surface in board.observe() {
        for f in surface.solid.0 {
            if let Some(color) = f.sticker {
                let normal = (f.normal * 10000.).round().as_ivec3().to_array();
                let offset = (f.normal.dot(f.vertices[0]) * 10000.).round() as i64;
                let counts = groups.entry(normal).or_insert_with(BTreeMap::new);
                *counts.entry((offset, color)).or_insert(0usize) += 1;
            }
        }
    }
    let mut summary = String::from("每行=外法线(单位万分之一) 高度(万分之一)/色号*贴纸数\n");
    for ([x, y, z], counts) in groups {
        summary.push_str(&format!("{x},{y},{z}"));
        for ((offset, color), count) in counts {
            summary.push_str(&format!(" {offset}/{color}*{count}"));
        }
        summary.push('\n');
    }
    let mut table = Table::from_boards(reference, board, 512)?;
    let front = table.apply(Command::Look)?;
    let back = table.apply(Command::Opposite)?;
    fs::create_dir(&dir)?;
    fs::write(dir.join("front.png"), front.png)?;
    fs::write(dir.join("back.png"), back.png)?;
    fs::write(dir.join("summary.txt"), &summary)?;
    print!("{summary}");
    Ok(())
}
