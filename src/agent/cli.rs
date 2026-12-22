use super::{Notebook, Player, complete, run, save, scramble};
use crate::observation::Table;
use crate::research::ResearchLimits;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

struct Options {
    home: PathBuf,
    puzzle: String,
    setup: Option<Vec<String>>,
    length: i64,
    seed: Option<i128>,
    per_call: Option<i64>,
    tokens: Option<i64>,
    reasoning: Option<String>,
    research: bool,
    help: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            home: Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/agent"),
            puzzle: "3x3".into(),
            setup: None,
            length: 3,
            seed: None,
            per_call: None,
            tokens: None,
            reasoning: None,
            research: false,
            help: false,
        }
    }
}

fn usage() -> &'static str {
    "usage: cubex-agent [--home PATH] [--puzzle ID] [--setup MOVE ... | --length N]
                    [--seed N] [--per-call N] [--tokens N]
                    [--reasoning off|low|medium|high|max] [--research]"
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut length_seen = false;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        let mut value = |name: &str| -> Result<String, String> {
            index += 1;
            args.get(index)
                .cloned()
                .ok_or_else(|| format!("argument {name}: expected one argument"))
        };
        match arg {
            "-h" | "--help" => {
                options.help = true;
                return Ok(options);
            }
            "--home" => options.home = PathBuf::from(value("--home")?),
            "--puzzle" => options.puzzle = value("--puzzle")?,
            "--length" => {
                if options.setup.is_some() {
                    return Err("argument --length: not allowed with argument --setup".into());
                }
                length_seen = true;
                options.length = value("--length")?
                    .parse()
                    .map_err(|_| "argument --length: invalid int value".to_owned())?;
            }
            "--setup" => {
                if length_seen {
                    return Err("argument --setup: not allowed with argument --length".into());
                }
                let mut moves = Vec::new();
                while index + 1 < args.len() && !args[index + 1].starts_with("--") {
                    index += 1;
                    moves.push(args[index].clone());
                }
                if moves.is_empty() {
                    return Err("argument --setup: expected at least one argument".into());
                }
                options.setup = Some(moves);
            }
            "--seed" => {
                options.seed = Some(
                    value("--seed")?
                        .parse()
                        .map_err(|_| "argument --seed: invalid int value".to_owned())?,
                )
            }
            "--per-call" => {
                options.per_call = Some(
                    value("--per-call")?
                        .parse()
                        .map_err(|_| "argument --per-call: invalid int value".to_owned())?,
                )
            }
            "--tokens" => {
                options.tokens = Some(
                    value("--tokens")?
                        .parse()
                        .map_err(|_| "argument --tokens: invalid int value".to_owned())?,
                )
            }
            "--research" => options.research = true,
            "--reasoning" => {
                let reasoning = value("--reasoning")?;
                if !matches!(
                    reasoning.as_str(),
                    "off" | "low" | "medium" | "high" | "max"
                ) {
                    return Err(
                        "argument --reasoning: expected one of off, low, medium, high, max".into(),
                    );
                }
                options.reasoning = Some(reasoning);
            }
            _ => return Err(format!("unrecognized argument: {arg}")),
        }
        index += 1;
    }
    if options.length <= 0
        || options.tokens.is_some_and(|n| n <= 0)
        || options.per_call.is_some_and(|n| n <= 0)
    {
        return Err("length and token budgets must be positive".into());
    }
    if options.puzzle != "3x3" && options.setup.as_ref().is_none_or(|moves| moves.is_empty()) {
        return Err("provide --setup for non-classic puzzles".into());
    }
    Ok(options)
}

fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let hour = rest / 3600;
    let minute = (rest % 3600) / 60;
    let second = rest % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

fn run_cli(options: Options) -> Result<i32, String> {
    let setup = options
        .setup
        .unwrap_or_else(|| scramble(options.length as usize, options.seed));
    let key = std::env::var("DEEPSEEK_API_KEY")
        .ok()
        .filter(|key| !key.is_empty())
        .or_else(|| rpassword::prompt_password("DeepSeek API key: ").ok())
        .filter(|key| !key.is_empty())
        .ok_or_else(|| "missing API key".to_owned())?;

    let game = format!("{}-{:08x}", timestamp(), fastrand::u32(..));
    let directory = options.home.join("runs").join(&game);
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let directory = fs::canonicalize(&directory).unwrap_or(directory);
    println!("{}", directory.display());
    let _ = std::io::Write::flush(&mut std::io::stdout());
    save(
        &directory.join("host.json"),
        &json!({
            "puzzle": options.puzzle,
            "setup": setup,
            "tokens": options.tokens,
            "per_call": options.per_call,
            "reasoning": options.reasoning.clone(),
            "mode": if options.research { "research" } else { "visual" },
        }),
    )?;
    let table = Table::new(&options.puzzle, 512, &setup)
        .map_err(|error| format!("observe failed, check puzzle and setup: {error}"))?;
    let db_path = options.home.join("notes.db");
    let notes = Notebook::open(&db_path, &options.puzzle, &game)?;
    let mut player = if options.research {
        Player::new_research(
            table,
            notes,
            &options.puzzle,
            directory,
            ResearchLimits::default(),
        )?
    } else {
        Player::new(table, notes, &options.puzzle, directory)?
    };
    player.reasoning = options.reasoning;
    let result = run(
        &mut player,
        |request| complete(request, &key),
        options.tokens,
        options.per_call,
    )?;
    println!(
        "{}",
        serde_json::to_string(&result).map_err(|e| e.to_string())?
    );
    Ok(
        if result.get("status").and_then(serde_json::Value::as_str) == Some("error") {
            1
        } else {
            0
        },
    )
}

pub fn main(args: Vec<String>) -> i32 {
    let options = match parse_args(&args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\n{}", usage());
            return 2;
        }
    };
    if options.help {
        println!(
            "Run one puzzle session using the Rust observation table and DeepSeek.\n\n{}\n\n\
             --reasoning selects the thinking level; off disables thinking and the\n\
             provider default is used when it is omitted.\n\
             --research enables the research workspace: exported puzzle files, file tools\n\
             and a sandboxed Lua 5.4 runtime for this run.",
            usage()
        );
        return 0;
    }
    match run_cli(options) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Error: {error}");
            1
        }
    }
}
