//! One JSON command per line on stdin, one receipt per line on stdout.
use cubex::observation::{Command, Table};
use serde_json::json;
use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::PathBuf,
};

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let id = args
        .next()
        .ok_or("usage: observe PUZZLE OUTPUT_DIR [SETUP_MOVE ...]")?;
    let dir = PathBuf::from(args.next().ok_or("missing output directory")?);
    let mut table = Table::new(&id, 512, &args.collect::<Vec<_>>())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        let command = serde_json::from_str::<Command>(&line).map_err(|e| e.to_string());
        let result = match command.and_then(|c| table.apply(c)) {
            Ok(mut frame) => {
                let file = dir.join(format!("{:04}.png", index + 1));
                fs::write(&file, frame.png).map_err(|e| e.to_string())?;
                frame.receipt["image"] = json!(file);
                frame.receipt
            }
            Err(e) => json!({"error":e}),
        };
        println!("{}", result);
        io::stdout().flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}
