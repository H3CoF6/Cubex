use cubex::Board;
use cubex::agent::{LiveEvent, LiveHooks, Notebook, Player, StreamEvent, Toolbox, run, run_live};
use cubex::observation::Table;
use cubex::research::ResearchLimits;
use cubex_core::Puzzle;
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "cubex-research-test-{}-{:016x}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn table(puzzle: &str, moves: &[&str]) -> Table {
    let setup: Vec<String> = moves.iter().map(|s| (*s).to_owned()).collect();
    Table::new(puzzle, 256, &setup).unwrap()
}

fn toolbox(puzzle: &str, moves: &[&str], run_dir: &Path, limits: ResearchLimits) -> Toolbox {
    fs::create_dir_all(run_dir).unwrap();
    let notes = Notebook::open(&run_dir.join("notes.db"), puzzle, "test").unwrap();
    let mut tb = Toolbox::new(table(puzzle, moves), notes, puzzle);
    tb.enable_research(run_dir, puzzle, limits).unwrap();
    tb
}

fn map(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn call(tb: &mut Toolbox, op: &str, fields: Value) -> Value {
    let mut action = map(fields);
    action.insert("op".into(), Value::String(op.into()));
    tb.apply(&action).receipt
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn reply(actions: Vec<Value>) -> Value {
    json!({
        "choices": [{
            "message": {"content": json!({"memo": "test", "actions": actions}).to_string()},
            "finish_reason": "stop",
        }],
        "usage": {"prompt_tokens": 20, "completion_tokens": 10},
    })
}

fn state_text(request: &Value) -> String {
    request["messages"][1]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn state_json(request: &Value) -> Value {
    serde_json::from_str(&state_text(request)).unwrap()
}

fn player_research(puzzle: &str, moves: &[&str], run_dir: &Path, limits: ResearchLimits) -> Player {
    fs::create_dir_all(run_dir).unwrap();
    let notes = Notebook::open(&run_dir.join("notes.db"), puzzle, "test").unwrap();
    Player::new_research(
        table(puzzle, moves),
        notes,
        puzzle,
        run_dir.to_path_buf(),
        limits,
    )
    .unwrap()
}

#[test]
fn classic_export_matches_engine() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut tb = toolbox("3x3", &["R"], &run_dir, ResearchLimits::default());
    let workspace = run_dir.join("workspace");
    for name in [
        "puzzle/definition.json",
        "puzzle/expanded.json",
        "puzzle/solved.json",
        "puzzle/current.json",
        "puzzle/schema.md",
    ] {
        assert!(workspace.join(name).is_file(), "missing {name}");
    }
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let expanded = read_json(&workspace.join("puzzle/expanded.json"));
    let solved = read_json(&workspace.join("puzzle/solved.json"));
    let current = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(definition["puzzle"], "3x3");
    assert_eq!(definition["kind"], "classic");
    let id = definition["definition_id"].as_str().unwrap();
    assert_eq!(solved["definition_id"], id);
    assert_eq!(current["definition_id"], id);
    assert_eq!(solved["solved"], true);
    assert_eq!(current["solved"], false);
    assert_eq!(current["revision"], 0);
    assert_eq!(definition["moves"]["R"]["axis"], "A");
    assert_eq!(definition["moves"]["R"]["region"], 1);
    assert_eq!(definition["moves"]["R"]["degrees"], 90.0);
    assert_eq!(definition["moves"]["R'"]["degrees"], -90.0);
    assert_eq!(definition["moves"]["R2"]["degrees"], 180.0);
    // 54 cells, solved faces uniform, current faces match the engine board.
    let mut total = 0;
    for face in ["U", "F", "R", "D", "B", "L"] {
        let rows = current["state"]["faces"][face].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        for row in rows {
            assert_eq!(row.as_str().unwrap().chars().count(), 3);
            total += 3;
        }
        let solved_rows = solved["state"]["faces"][face].as_array().unwrap();
        let colors: std::collections::BTreeSet<_> = solved_rows
            .iter()
            .flat_map(|row| row.as_str().unwrap().chars())
            .collect();
        assert_eq!(colors.len(), 1, "solved face {face} not uniform");
    }
    assert_eq!(total, 54);
    assert_ne!(current["state"]["faces"], solved["state"]["faces"]);
    assert_eq!(expanded["solved_faces"]["U"], solved["state"]["faces"]["U"]);
    assert!(current["state"]["edges"]["D"].as_array().is_some());
    // Twisting the engine back solves it; camera and reads do not change revision.
    let reference = Board::load(0);
    let moved = reference.clone().attempt(&"R".to_owned()).unwrap();
    assert!(!moved.is_solved());
    assert!(moved.attempt(&"R'".to_owned()).unwrap().is_solved());
    let before = fs::read(&workspace.join("puzzle/current.json")).unwrap();
    let look = call(&mut tb, "look", json!({}));
    assert_eq!(look["solved"], false);
    let revision = call(
        &mut tb,
        "json_read",
        json!({"path": "puzzle/current.json", "pointer": "/revision"}),
    );
    assert_eq!(revision["value"], 0);
    let id_read = call(
        &mut tb,
        "json_read",
        json!({"path": "puzzle/current.json", "pointer": "/definition_id"}),
    );
    assert_eq!(id_read["value"], id);
    let after = fs::read(&workspace.join("puzzle/current.json")).unwrap();
    assert_eq!(before, after);
    // Reverse twist advances revision and restores solved.
    let undo = call(
        &mut tb,
        "twist",
        json!({"axis": "A", "region": 1, "degrees": -90}),
    );
    assert_eq!(undo["outcome"], "applied");
    let current = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(current["revision"], 1);
    assert_eq!(current["solved"], true);
    assert_eq!(current["state"]["faces"], solved["state"]["faces"]);
    // Definition and solved files stay stable.
    assert_eq!(
        read_json(&workspace.join("puzzle/definition.json")),
        definition
    );
    assert_eq!(read_json(&workspace.join("puzzle/solved.json")), solved);
}

#[test]
fn lua_math_json_and_binary_roundtrip() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut tb = toolbox("3x3", &["R"], &run_dir, ResearchLimits::default());
    let result = call(
        &mut tb,
        "lua_eval",
        json!({
            "code": r#"
print("hello")
local decoded = json.decode('{"a":[1,2,3],"b":null,"empty":[],"text":"中文"}')
assert(decoded.a[1] == 1 and decoded.a[3] == 3)
assert(decoded.b == json.null)
assert(#decoded.empty == 0)
local encoded = json.encode(decoded)
local round = json.decode(encoded)
assert(round.a[2] == 2 and round.text == "中文")
assert(tonumber(json.encode(json.array())) == nil)
assert(json.encode(json.array()) == "[]")
assert((7 & 3) == 3 and (1 << 4) == 16)
fs.write_bytes("bin/data.bin", string.char(0, 1, 2, 255))
local raw = fs.read_bytes("bin/data.bin")
local hex = ""
for i = 1, #raw do hex = hex .. string.format("%02x", raw:byte(i)) end
fs.write("work/out.json", json.encode({hex = hex, values = {a = 1, b = 2}}))
return 42, "ok", {hex = hex}
"#
        }),
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["output"], "hello\n");
    assert_eq!(result["returns"][0], 42);
    assert_eq!(result["returns"][1], "ok");
    assert_eq!(result["returns"][2]["hex"], "000102ff");
    assert!(result["elapsed_seconds"].as_f64().unwrap() >= 0.0);
    let saved = read_json(&run_dir.join("workspace/work/out.json"));
    assert_eq!(saved["hex"], "000102ff");
    assert_eq!(saved["values"]["b"], 2);
    // No process, environment, network or arbitrary file access.
    let probe = call(
        &mut tb,
        "lua_eval",
        json!({
            "code": r#"
assert(io == nil and os == nil and package == nil and debug == nil)
assert(dofile == nil and loadfile == nil)
local ok = pcall(function() return fs.read("../host.json") end)
assert(not ok)
return "isolated"
"#
        }),
    );
    assert_eq!(probe["ok"], true, "{probe}");
    assert_eq!(probe["returns"][0], "isolated");
}

fn assembly_snapshot(board: &Board) -> Value {
    match board {
        Board::Puppet(a) | Board::Wall(a) | Board::Bagua(a) => {
            serde_json::to_value(a.snapshot("test")).unwrap()
        }
        Board::Pcubes(p) => serde_json::to_value(p.assembly.snapshot("test")).unwrap(),
        _ => panic!("not an assembly"),
    }
}

#[test]
fn skewb_wall_bagua_and_puppet_exports_match_engine() {
    // Skewb: part cuts and live poses correspond one to one.
    let temp = TempDir::new();
    let run_dir = temp.path().join("skewb");
    let reference = Board::load(4);
    let skewb_move = reference.grips().keys().next().unwrap().clone();
    let current = reference.clone().attempt(&skewb_move).unwrap();
    let tb = toolbox("skewb", &[&skewb_move], &run_dir, ResearchLimits::default());
    drop(tb);
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let expanded = read_json(&workspace.join("puzzle/expanded.json"));
    let solved = read_json(&workspace.join("puzzle/solved.json"));
    let live = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(definition["kind"], "assembly");
    assert_eq!(definition["assembly"]["part_count"], reference.part_count());
    assert_eq!(
        expanded["parts"].as_array().unwrap().len(),
        reference.part_count()
    );
    assert_eq!(
        live["state"]["snapshot"]["parts"].as_array().unwrap().len(),
        reference.part_count()
    );
    assert_eq!(solved["solved"], true);
    assert_eq!(live["solved"], false);
    assert_ne!(
        live["state"]["snapshot"]["parts"],
        solved["state"]["snapshot"]["parts"]
    );
    assert_ne!(live["state"]["stickers"], solved["state"]["stickers"]);
    assert_ne!(
        assembly_snapshot(&current)["parts"],
        assembly_snapshot(&reference)["parts"]
    );
    assert_eq!(
        live["state"]["snapshot"]["parts"],
        assembly_snapshot(&current)["parts"]
    );
    // White/colored sticker entries link parts, faces and coordinates.
    let stickers = live["state"]["stickers"].as_array().unwrap();
    assert!(!stickers.is_empty());
    assert!(stickers[0]["part"].as_u64().is_some());
    assert_eq!(stickers[0]["center"].as_array().unwrap().len(), 3);
    assert_eq!(stickers[0]["normal"].as_array().unwrap().len(), 3);

    // Wall: old-style turns/axes export, move changes parts, inverse restores.
    let run_dir = temp.path().join("wall");
    let wall = Board::load(2);
    let wall_move = wall
        .grips()
        .keys()
        .find(|name| wall.attempt(*name).is_some())
        .unwrap()
        .clone();
    let wall_after = wall.clone().attempt(&wall_move).unwrap();
    let _tb = toolbox(
        "wallcube",
        &[&wall_move],
        &run_dir,
        ResearchLimits::default(),
    );
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let live = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(definition["kind"], "assembly");
    assert!(definition["assembly"]["axes"].as_array().is_some());
    assert!(
        definition["assembly"]["moves"]
            .as_object()
            .unwrap()
            .contains_key(&wall_move)
    );
    assert_eq!(
        live["state"]["snapshot"]["parts"],
        assembly_snapshot(&wall_after)["parts"]
    );
    assert_ne!(
        live["state"]["snapshot"]["parts"],
        assembly_snapshot(&wall)["parts"]
    );

    // Bagua: 146 builder parts, frame follows A0L1, A2L2 axis matches engine.
    let run_dir = temp.path().join("bagua");
    let bagua = Board::load(3);
    let bagua_after = bagua.clone().attempt(&"A0L1".to_owned()).unwrap();
    let _tb = toolbox("bagua", &["A0L1"], &run_dir, ResearchLimits::default());
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let expanded = read_json(&workspace.join("puzzle/expanded.json"));
    let solved = read_json(&workspace.join("puzzle/solved.json"));
    let live = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(definition["assembly"]["part_count"], 146);
    assert_eq!(expanded["parts"].as_array().unwrap().len(), 146);
    let solved_rot = quat(&solved["state"]["frame"]["rotation"]);
    let live_rot = quat(&live["state"]["frame"]["rotation"]);
    assert!(solved_rot.angle_between(live_rot) > 0.1);
    let engine_rot = bagua_after.frame();
    assert!(engine_rot.angle_between(live_rot) < 1e-6);
    let home_axis = vec3(&definition["assembly"]["moves"]["A2L2"]["axis"]);
    let rotated = live_rot * home_axis;
    let engine_axis = bagua_after.grips()["A2L2"].axis;
    assert!(rotated.distance(engine_axis) < 1e-6);
    assert_eq!(solved["solved"], true);
    assert!(
        bagua_after
            .attempt(&"A0L1'".to_owned())
            .unwrap()
            .is_solved()
    );

    // Puppet I: home solved state is separate from the share saved snapshot.
    let share = include_str!("../crates/cubex-twistylab/tests/puppet.code");
    let run_dir = temp.path().join("puppet");
    let puppet = Board::load(1);
    assert!(puppet.is_solved());
    let u = puppet.clone().attempt(&"u".to_owned()).unwrap();
    assert!(u.attempt(&"R".to_owned()).is_some());
    assert!(u.attempt(&"R'".to_owned()).is_none());
    assert!(u.attempt(&"R2'".to_owned()).is_none());
    let r2 = u.attempt(&"R2".to_owned()).unwrap();
    assert!(!r2.is_solved());
    let r2p = r2.attempt(&"R2'".to_owned()).unwrap();
    assert_ne!(
        assembly_snapshot(&r2)["parts"],
        assembly_snapshot(&r2p)["parts"]
    );
    assert_ne!(
        assembly_snapshot(&u)["parts"],
        assembly_snapshot(&r2)["parts"]
    );
    let _tb = toolbox("puppet", &["u"], &run_dir, ResearchLimits::default());
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let solved = read_json(&workspace.join("puzzle/solved.json"));
    let live = read_json(&workspace.join("puzzle/current.json"));
    let discrete = cubex_twistylab::import_solved(share).unwrap();
    let action = discrete.named("u");
    let next = discrete.attempt(&action).unwrap();
    assert_eq!(
        live["state"]["discrete"]["stickers"],
        serde_json::to_value(next.slot_stickers()).unwrap()
    );
    assert_eq!(
        live["state"]["discrete"]["bundles"],
        serde_json::to_value(next.groups()).unwrap()
    );
    assert_eq!(
        solved["state"]["discrete"]["stickers"],
        definition["discrete"]["goal"]
    );
    assert_ne!(
        live["state"]["discrete"]["stickers"],
        solved["state"]["discrete"]["stickers"]
    );
    assert_eq!(live["solved"], false);
    assert_ne!(
        live["state"]["snapshot"]["parts"],
        solved["state"]["snapshot"]["parts"]
    );
}

fn quat(value: &Value) -> glam::DQuat {
    let a = value.as_array().unwrap();
    glam::DQuat::from_array([
        a[0].as_f64().unwrap(),
        a[1].as_f64().unwrap(),
        a[2].as_f64().unwrap(),
        a[3].as_f64().unwrap(),
    ])
    .normalize()
}

fn vec3(value: &Value) -> glam::DVec3 {
    let a = value.as_array().unwrap();
    glam::DVec3::new(
        a[0].as_f64().unwrap(),
        a[1].as_f64().unwrap(),
        a[2].as_f64().unwrap(),
    )
}

#[test]
fn old_turns_catalog_and_twistylab_bandage_exports() {
    let entries = cubex::board::catalog_entries();
    let legacy = entries
        .iter()
        .enumerate()
        .find(|(_, entry)| {
            entry.definition.contains("\"turns\"")
                && !entry.definition.contains("\"selections\"")
                && entry.definition.len() < 5000
        })
        .unwrap();
    let puzzle = format!("pcubes-{}", legacy.0);
    let index = cubex::cubes()
        .iter()
        .position(|spec| spec.id == puzzle)
        .unwrap();
    let reference = Board::load(index);
    let mut chosen = None;
    for name in reference.grips().keys() {
        if let Some(moved) = reference.attempt(name)
            && !moved.is_solved()
        {
            chosen = Some((name.clone(), moved));
            break;
        }
    }
    let (move_name, moved) = chosen.expect("catalog move");
    let temp = TempDir::new();
    let run_dir = temp.path().join("pcubes");
    let _tb = toolbox(&puzzle, &[&move_name], &run_dir, ResearchLimits::default());
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let live = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(definition["kind"], "assembly");
    assert!(definition["assembly"]["moves"][&move_name].is_object());
    assert_eq!(
        live["state"]["snapshot"]["parts"],
        assembly_snapshot(&moved)["parts"]
    );
    assert_eq!(live["solved"], false);
    println!("legacy catalog {puzzle} move {move_name}");

    // TwistyLab: an entry with bundles, stickers and expanded turns match engine.
    let entries = cubex::board::twistylab_entries();
    let mut found = None;
    for entry in entries {
        let Ok(t) = cubex_twistylab::Twistylab::load(&entry.code) else {
            continue;
        };
        if t.mechanism().groups().is_empty() {
            continue;
        }
        if let Some(name) = t.moves.iter().find(|name| {
            t.attempt(name)
                .is_some_and(|next| next.stickers() != t.stickers())
        }) {
            let id = format!("twistylab-{}", entry.gallery);
            found = Some((id, entry.name.clone(), name.clone()));
            break;
        }
    }
    let (id, name, move_name) = found.expect("bandaged twistylab sample");
    let index = cubex::cubes()
        .iter()
        .position(|spec| spec.id == id)
        .unwrap();
    let reference = Board::load(index);
    let Board::Twistylab(ref_t) = &reference else {
        panic!("expected twistylab");
    };
    let next = ref_t.attempt(&move_name).unwrap();
    let run_dir = temp.path().join("twistylab");
    let _tb = toolbox(&id, &[&move_name], &run_dir, ResearchLimits::default());
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let expanded = read_json(&workspace.join("puzzle/expanded.json"));
    let solved = read_json(&workspace.join("puzzle/solved.json"));
    let live = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(definition["kind"], "discrete");
    assert!(expanded["discrete"]["turns"][&move_name]["layer"].is_object());
    assert!(expanded["tiles"].as_array().unwrap().len() >= 54);
    let live_colors: Vec<String> = live["state"]["stickers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["color"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(live_colors, next.stickers());
    assert_eq!(
        live["state"]["bundles"],
        serde_json::to_value(next.mechanism().groups()).unwrap()
    );
    assert_eq!(
        solved["state"]["bundles"],
        serde_json::to_value(ref_t.mechanism().groups()).unwrap()
    );
    assert_ne!(live["solved"], true);
    println!("twistylab sample {id} {name} move {move_name}");
}

#[test]
fn catalog_exports_include_source_and_full_solved_criteria() {
    let entries = cubex::board::catalog_entries();
    let pick = |predicate: &dyn Fn(&Value) -> bool| -> (usize, Value) {
        let mut best: Option<(usize, usize, Value)> = None;
        for (index, entry) in entries.iter().enumerate() {
            if entry.definition.len() > 50_000 {
                continue;
            }
            let Ok(raw) = serde_json::from_str::<Value>(&entry.definition) else {
                continue;
            };
            if !predicate(&raw) {
                continue;
            }
            if best
                .as_ref()
                .is_none_or(|(_, len, _)| entry.definition.len() < *len)
            {
                best = Some((index, entry.definition.len(), raw));
            }
        }
        let (index, _, raw) = best.expect("catalog sample");
        (index, raw)
    };
    let temp = TempDir::new();

    // Parameterized solved rule.
    let (index, raw) = pick(&|raw| {
        raw.get("solved")
            .and_then(|solved| solved.get("plane_count"))
            .is_some()
    });
    let parameter = raw["solved"]["plane_count"].as_u64().unwrap();
    let puzzle = format!("pcubes-{index}");
    let run_dir = temp.path().join("plane");
    let _tb = toolbox(&puzzle, &[], &run_dir, ResearchLimits::default());
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let expanded = read_json(&workspace.join("puzzle/expanded.json"));
    let current = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(definition["source_definition"], raw);
    assert_eq!(definition["assembly"]["solved_rule"], "plane_count");
    assert_eq!(
        definition["assembly"]["solved"]["parameter"],
        json!(parameter)
    );
    assert_eq!(
        definition["assembly"]["solved_rule_parameter"],
        json!(parameter)
    );
    let id = definition["definition_id"].as_str().unwrap();
    assert_eq!(expanded["definition_id"], id);
    assert_eq!(current["definition_id"], id);
    assert_eq!(expanded["format"], definition["format"]);
    assert_eq!(expanded["puzzle"], puzzle);
    println!("parameterized sample {puzzle} {parameter}");

    // Saved-pattern solved rule.
    let (index, raw) =
        pick(&|raw| raw.get("solved").and_then(Value::as_str) == Some("saved_patterns"));
    let puzzle = format!("pcubes-{index}");
    let loaded = Board::load(cubex::board::BUILTIN_CUBES + index);
    let Board::Pcubes(pcubes) = &loaded else {
        panic!("expected pCubes sample");
    };
    let engine_patterns = pcubes.assembly.saved_patterns();
    assert!(!engine_patterns.is_empty());
    let run_dir = temp.path().join("saved");
    let _tb = toolbox(&puzzle, &[], &run_dir, ResearchLimits::default());
    let workspace = run_dir.join("workspace");
    let definition = read_json(&workspace.join("puzzle/definition.json"));
    let solved = &definition["assembly"]["solved"];
    assert_eq!(solved["rule"], "saved_patterns");
    let patterns = solved["saved_patterns"].as_array().unwrap();
    assert_eq!(patterns.len(), engine_patterns.len());
    for (pattern, engine) in patterns.iter().zip(&engine_patterns) {
        let stickers = pattern.as_array().unwrap();
        assert_eq!(stickers.len(), engine.len());
        let first = &stickers[0];
        assert_eq!(first["center"].as_array().unwrap().len(), 3);
        assert_eq!(first["normal"].as_array().unwrap().len(), 3);
        assert!(first["color"].is_u64());
    }
    assert_eq!(definition["source_definition"], raw);
    println!("saved-pattern sample {puzzle} patterns {}", patterns.len());
}

#[test]
fn feedback_history_keeps_recent_rounds_and_caches_unchanged_reads() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R"], &run_dir, ResearchLimits::default());
    let mut answers = VecDeque::from([
        reply(vec![
            json!({"op": "write", "path": "work/note.txt", "content": "alpha"}),
            json!({"op": "read", "path": "work/note.txt"}),
        ]),
        reply(vec![json!({"op": "read", "path": "work/note.txt"})]),
        reply(vec![
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}),
        ]),
    ]);
    let mut requests: Vec<Value> = Vec::new();
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            answers.pop_front().ok_or_else(|| "no answer".to_owned())
        },
        None::<i64>,
        None::<i64>,
    )
    .unwrap();
    assert_eq!(result["status"], "solved");
    assert_eq!(result["calls"], 3);

    let second = state_json(&requests[1]);
    let feedback = second["feedback"].as_array().unwrap();
    assert_eq!(feedback.len(), 2, "{feedback:?}");
    assert_eq!(feedback[0]["op"], "write");
    assert_eq!(feedback[1]["op"], "read");
    assert_eq!(feedback[1]["content"], "alpha");
    assert_eq!(feedback[1]["round"], 1);
    assert!(second["earlier_feedback"].as_array().unwrap().is_empty());
    assert!(
        second["recent"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry[0]["op"] == "read" && entry[0]["path"] == "work/note.txt"),
        "{:?}",
        second["recent"]
    );

    let third = state_json(&requests[2]);
    let feedback = third["feedback"].as_array().unwrap();
    assert_eq!(feedback.len(), 1, "{feedback:?}");
    assert_eq!(feedback[0]["cached"], true);
    assert_eq!(feedback[0]["unchanged"], true);
    assert_eq!(feedback[0]["op"], "read");
    assert_eq!(feedback[0]["path"], "work/note.txt");
    assert_eq!(feedback[0]["see_round"], 1);
    assert_eq!(feedback[0]["round"], 2);
    let earlier = third["earlier_feedback"].as_array().unwrap();
    let original = earlier
        .iter()
        .find(|entry| entry["op"] == "read" && entry["round"] == 1)
        .expect("round 1 read receipt in earlier_feedback");
    assert_eq!(original["content"], "alpha");
    assert_eq!(original["path"], "work/note.txt");
    assert!(original.get("compressed").is_none());
}

#[test]
fn feedback_history_compresses_old_receipts_and_emits_stall_hint() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R"], &run_dir, ResearchLimits::default());
    let mut requests: Vec<Value> = Vec::new();
    let read = json!({"op": "json_read", "path": "puzzle/current.json", "pointer": "/revision"});
    let answers = [
        reply(vec![read.clone()]),
        reply(vec![read.clone()]),
        reply(vec![read.clone()]),
        reply(vec![read.clone()]),
        reply(vec![read.clone()]),
        reply(vec![read.clone()]),
        reply(vec![
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}),
        ]),
    ];
    let mut iter = answers.into_iter();
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            iter.next().ok_or_else(|| "no answer".to_owned())
        },
        None::<i64>,
        None::<i64>,
    )
    .unwrap();
    assert_eq!(result["status"], "solved");
    assert_eq!(result["calls"], 7);
    assert_eq!(requests.len(), 7);
    for index in 0..6 {
        let state = state_json(&requests[index]);
        assert!(
            state.get("stall_hint").is_none(),
            "premature stall hint at request {}: {state}",
            index + 1
        );
    }

    let third = state_json(&requests[2]);
    assert_eq!(third["feedback"][0]["cached"], true, "{third}");
    assert_eq!(third["earlier_feedback"][0]["round"], 1);

    let fourth = state_json(&requests[3]);
    assert!(
        fourth["feedback"][0].get("cached").is_none(),
        "cache must miss after the source receipt is compressed: {fourth}"
    );
    assert_eq!(fourth["feedback"][0]["value"], 0);
    let earlier = fourth["earlier_feedback"].as_array().unwrap();
    assert!(
        earlier
            .iter()
            .any(|entry| entry["round"] == 1 && entry["compressed"] == true),
        "{earlier:?}"
    );

    let seventh = state_json(&requests[6]);
    let hint = seventh["stall_hint"].as_str().expect("stall hint");
    assert!(hint.contains("连续"), "{hint}");
    assert!(hint.contains("6"), "{hint}");
}

#[test]
fn feedback_pages_reconstruct_long_utf8_content() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R"], &run_dir, ResearchLimits::default());
    let original: String = "中文abc".repeat(2000);
    assert!(original.len() > 8000);
    let mut collected = String::new();
    let mut offset = 0u64;
    let mut requests: Vec<Value> = Vec::new();
    let mut finished = false;
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            if requests.len() == 1 {
                return Ok(reply(vec![
                    json!({"op":"write","path":"u.txt","content":original}),
                    json!({"op":"read","path":"u.txt","offset":0,"limit":65536}),
                ]));
            }
            let state = state_json(request);
            let feedback = state["feedback"].as_array().unwrap();
            let page = feedback.last().unwrap();
            assert_eq!(page["path"], "u.txt", "{page}");
            let part = page["content"].as_str().expect("page content missing");
            assert!(!part.is_empty());
            assert!(page.get("receipt_preview").is_none());
            collected.push_str(part);
            offset = page["next"].as_u64().unwrap();
            if collected.len() < original.len() {
                assert_eq!(offset, collected.len() as u64);
                assert_eq!(page["truncated"], true);
                Ok(reply(vec![
                    json!({"op":"read","path":"u.txt","offset":offset,"limit":65536}),
                ]))
            } else {
                assert_eq!(page["truncated"], false, "{page}");
                finished = true;
                Ok(reply(vec![
                    json!({"op":"twist","axis":"A","region":1,"degrees":-90}),
                ]))
            }
        },
        100,
        100,
    )
    .unwrap();
    assert!(finished);
    assert_eq!(collected, original);
    assert_eq!(result["status"], "solved");
}

#[test]
fn assembly_public_actions_execute_and_follow_frame() {
    let temp = TempDir::new();
    // Puppet public actions: inverse and both directed half turns from `u`.
    let run_dir = temp.path().join("puppet");
    let mut tb = toolbox("puppet", &["u"], &run_dir, ResearchLimits::default());
    let definition = read_json(&run_dir.join("workspace/puzzle/definition.json"));
    let moves = &definition["assembly"]["moves"];
    for name in ["R", "R'", "R2", "R2'"] {
        assert!(moves[name]["action"]["axis"].is_string(), "{name}");
        assert!(moves[name]["action"]["region"].as_u64().is_some(), "{name}");
        assert!(moves[name]["action"]["degrees"].is_f64(), "{name}");
        let keys: Vec<_> = moves[name]["action"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys, ["axis", "degrees", "region"], "{name}");
    }
    let r = moves["R"]["action"].clone();
    assert_eq!(r["degrees"], 90.0);
    assert_eq!(moves["R'"]["action"]["degrees"], -90.0);
    assert_eq!(moves["R2"]["action"]["degrees"], 180.0);
    assert_eq!(moves["R2'"]["action"]["degrees"], -180.0);
    let apply = |tb: &mut Toolbox, action: &Value| call(tb, "twist", action.clone());
    let before = read_json(&run_dir.join("workspace/puzzle/current.json"));
    let applied = apply(&mut tb, &r);
    assert_eq!(applied["outcome"], "applied", "{applied}");
    assert_eq!(applied["solved"], false);
    let after_r = read_json(&run_dir.join("workspace/puzzle/current.json"));
    let back = apply(&mut tb, &moves["R'"]["action"]);
    assert_eq!(back["outcome"], "applied", "{back}");
    let undone = read_json(&run_dir.join("workspace/puzzle/current.json"));
    assert_eq!(
        undone["state"]["snapshot"]["parts"],
        before["state"]["snapshot"]["parts"]
    );
    assert_ne!(
        after_r["state"]["snapshot"]["parts"],
        before["state"]["snapshot"]["parts"]
    );
    assert_eq!(back["outcome"], "applied");
    let r2 = apply(&mut tb, &moves["R2"]["action"]);
    assert_eq!(r2["outcome"], "applied", "{r2}");
    let r2p = apply(&mut tb, &moves["R2'"]["action"]);
    assert_eq!(r2p["outcome"], "applied", "{r2p}");
    assert_eq!(r2p["solved"], false);

    // Bagua follow frame: exported action still runs the same named move.
    let run_dir = temp.path().join("bagua");
    let mut tb = toolbox("bagua", &["A0L1"], &run_dir, ResearchLimits::default());
    let definition = read_json(&run_dir.join("workspace/puzzle/definition.json"));
    let action = definition["assembly"]["moves"]["A2L2"]["action"].clone();
    let live = read_json(&run_dir.join("workspace/puzzle/current.json"));
    let frame = quat(&live["state"]["frame"]["rotation"]);
    assert!(frame.angle_between(glam::DQuat::IDENTITY) > 0.1);
    let turn = apply(&mut tb, &action);
    assert_eq!(turn["outcome"], "applied", "{turn}");

    // Steps actions: export only protocol fields and execute unchanged.
    let run_dir = temp.path().join("steps");
    let mut tb = toolbox("helicopter", &[], &run_dir, ResearchLimits::default());
    let definition = read_json(&run_dir.join("workspace/puzzle/definition.json"));
    let (step_name, step_action) = definition["assembly"]["moves"]
        .as_object()
        .unwrap()
        .iter()
        .find_map(|(name, grip)| {
            grip["action"]
                .get("steps")
                .map(|_| (name.clone(), grip["action"].clone()))
        })
        .expect("assembly steps action");
    let keys: Vec<_> = step_action.as_object().unwrap().keys().cloned().collect();
    assert_eq!(keys, ["axis", "region", "steps"], "{step_name}");
    let held = call(&mut tb, "hold", step_action.clone());
    assert!(held.get("error").is_none(), "{step_name} {held}");
    let stepped = apply(&mut tb, &step_action);
    assert_eq!(stepped["outcome"], "applied", "{step_name} {stepped}");
}

#[test]
fn revision_and_batch_semantics() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R", "U"], &run_dir, ResearchLimits::default());
    let mut answers = VecDeque::from([
        reply(vec![
            json!({"op": "read", "path": "puzzle/current.json"}),
            json!({"op": "twist", "axis": "B", "region": 1, "degrees": -90}),
            json!({"op": "read", "path": "puzzle/current.json"}),
        ]),
        reply(vec![
            json!({"op": "look"}),
            json!({"op": "write", "path": "notes/a.txt", "content": "hello"}),
            json!({
                "op": "lua_eval",
                "code": "local c=json.decode(fs.read('puzzle/current.json')); return c.revision"
            }),
            json!({"op": "note_create", "title": "t", "summary": "s", "content": "c"}),
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": 45}),
        ]),
        reply(vec![
            json!({"op": "read", "path": "puzzle/current.json"}),
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}),
        ]),
    ]);
    let mut requests: Vec<Value> = Vec::new();
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            answers.pop_front().ok_or_else(|| "no answer".to_owned())
        },
        None::<i64>,
        None::<i64>,
    )
    .unwrap();
    assert_eq!(result["status"], "solved");
    assert_eq!(result["calls"], 3);
    assert_eq!(result["applied"], 2);
    assert_eq!(result["blocked"], 0);
    // Round 2 request sees both reads from round 1: revision 0 then 1.
    let state = state_json(&requests[1]);
    let feedback = state["feedback"].as_array().unwrap();
    let first: Value = serde_json::from_str(feedback[0]["content"].as_str().unwrap()).unwrap();
    let second: Value = serde_json::from_str(feedback[1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(first["revision"], 0);
    assert_eq!(second["revision"], 1);
    assert_eq!(second["solved"], false);
    assert!(second["state"]["faces"].is_object());
    // Round 3 request sees round 2 receipts: write ok, Lua saw revision 1, note saved,
    // and the blocked/error twist in round 2 did not change the board.
    let state = state_json(&requests[2]);
    let feedback = state["feedback"].as_array().unwrap();
    let lua = feedback
        .iter()
        .find(|entry| entry["returns"].is_array())
        .expect("lua receipt in feedback");
    assert_eq!(lua["returns"][0], 1);
    assert!(
        feedback
            .iter()
            .any(|entry| entry["path"] == "notes/a.txt" && entry["bytes"] == 5)
    );
    assert!(feedback.iter().any(|entry| entry["saved"].is_i64()));
    // Final disk state is solved with revision 2.
    let workspace = run_dir.join("workspace");
    let current = read_json(&workspace.join("puzzle/current.json"));
    assert_eq!(current["revision"], 2);
    assert_eq!(current["solved"], true);
    let solved = read_json(&workspace.join("puzzle/solved.json"));
    assert_eq!(current["state"]["faces"], solved["state"]["faces"]);
    // Camera, notes, file writes and Lua do not advance revision.
    let mut tb = toolbox(
        "3x3",
        &["R", "U"],
        &temp.path().join("tb"),
        ResearchLimits::default(),
    );
    for (op, fields) in [
        ("look", json!({})),
        ("write", json!({"path": "x.txt", "content": "x"})),
        ("lua_eval", json!({"code": "return 1"})),
        (
            "note_create",
            json!({"title": "a", "summary": "b", "content": "c"}),
        ),
        ("twist", json!({"axis": "A", "region": 1, "degrees": 45})),
    ] {
        let receipt = call(&mut tb, op, fields);
        if op == "twist" {
            assert!(receipt.get("error").is_some());
        }
        let rev = call(
            &mut tb,
            "json_read",
            json!({"path": "puzzle/current.json", "pointer": "/revision"}),
        );
        assert_eq!(rev["value"], 0, "{op} must not change revision");
    }
}

#[test]
fn export_failure_is_explicit_and_recovers() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R", "U"], &run_dir, ResearchLimits::default());
    let workspace = player.workspace_dir().unwrap();
    let current_path = workspace.join("puzzle/current.json");
    fs::remove_file(&current_path).unwrap();
    fs::create_dir(&current_path).unwrap();
    let mut answers = VecDeque::from([
        reply(vec![
            json!({"op": "twist", "axis": "B", "region": 1, "degrees": -90}),
            json!({"op": "read", "path": "puzzle/current.json"}),
        ]),
        reply(vec![json!({"op": "read", "path": "puzzle/current.json"})]),
        reply(vec![
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}),
        ]),
    ]);
    let mut requests = Vec::new();
    let mut call_index = 0;
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            if call_index == 1 {
                fs::remove_dir(&current_path).unwrap();
            }
            call_index += 1;
            answers.pop_front().ok_or_else(|| "no answer".to_owned())
        },
        None::<i64>,
        None::<i64>,
    )
    .unwrap();
    assert_eq!(result["status"], "solved");
    assert_eq!(requests.len(), 3);
    let state = state_json(&requests[1]);
    let feedback = state["feedback"].as_array().unwrap();
    assert!(
        feedback[0]["error"]
            .as_str()
            .is_some_and(|message| message.contains("state export failed")),
        "{feedback:?}"
    );
    let state = state_json(&requests[2]);
    let feedback = state["feedback"].as_array().unwrap();
    let read: Value = serde_json::from_str(feedback[0]["content"].as_str().unwrap()).unwrap();
    assert_eq!(read["revision"], 1);
    let current = read_json(&current_path);
    assert_eq!(current["revision"], 2);
    assert_eq!(current["solved"], true);
    let solved = read_json(&workspace.join("puzzle/solved.json"));
    assert_eq!(current["state"]["faces"], solved["state"]["faces"]);
}

#[test]
fn file_tools_modules_edit_and_paging() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut tb = toolbox("3x3", &["R"], &run_dir, ResearchLimits::default());
    assert_eq!(
        call(&mut tb, "mkdir", json!({"path": "work"}))["created"],
        true
    );
    let module = "return { add = function(a, b) return a + b end }\n";
    assert!(
        call(
            &mut tb,
            "write",
            json!({"path": "work/mathlib.lua", "content": module})
        )["error"]
            .is_null()
    );
    let main = "local m = require('work.mathlib')\nlocal v = m.add(2, 3)\nfs.write('work/result.json', json.encode({value = v}))\nreturn v\n";
    call(
        &mut tb,
        "write",
        json!({"path": "work/main.lua", "content": main}),
    );
    let first = call(&mut tb, "lua", json!({"file": "work/main.lua"}));
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["returns"][0], 5);
    assert_eq!(
        read_json(&run_dir.join("workspace/work/result.json"))["value"],
        5
    );
    // Local edit of the imported module takes effect on the next run.
    let edit = call(
        &mut tb,
        "edit",
        json!({"path": "work/mathlib.lua", "old": "a + b", "new": "a + b + 10"}),
    );
    assert_eq!(edit["replaced"], 1, "{edit}");
    let second = call(&mut tb, "lua", json!({"file": "work/main.lua"}));
    assert_eq!(second["returns"][0], 15);
    assert_eq!(
        read_json(&run_dir.join("workspace/work/result.json"))["value"],
        15
    );
    assert_eq!(
        fs::read_to_string(run_dir.join("workspace/work/main.lua")).unwrap(),
        main
    );
    // Zero and multiple hits never modify the file.
    let dup = call(
        &mut tb,
        "write",
        json!({"path": "work/dup.txt", "content": "x x x"}),
    );
    assert!(dup.get("error").is_none());
    let before = fs::read(&run_dir.join("workspace/work/dup.txt")).unwrap();
    let zero = call(
        &mut tb,
        "edit",
        json!({"path": "work/dup.txt", "old": "zzz", "new": "y"}),
    );
    assert!(zero.get("error").is_some());
    let multi = call(
        &mut tb,
        "edit",
        json!({"path": "work/dup.txt", "old": "x", "new": "y"}),
    );
    assert!(multi.get("error").is_some());
    assert_eq!(
        fs::read(&run_dir.join("workspace/work/dup.txt")).unwrap(),
        before
    );
    let all = call(
        &mut tb,
        "edit",
        json!({"path": "work/dup.txt", "old": "x", "new": "y", "replace_all": true}),
    );
    assert_eq!(all["replaced"], 3);
    assert_eq!(
        fs::read_to_string(run_dir.join("workspace/work/dup.txt")).unwrap(),
        "y y y"
    );

    // UTF-8 boundaries, long lines, head/tail, grep and JSON pointer.
    let text = format!(
        "中文内容\n{}needle{}\n中文末行",
        "a".repeat(30000),
        "b".repeat(100)
    );
    call(
        &mut tb,
        "write",
        json!({"path": "work/paging.txt", "content": text}),
    );
    let part = call(
        &mut tb,
        "read",
        json!({"path": "work/paging.txt", "offset": 0, "limit": 4}),
    );
    assert_eq!(part["content"], "中");
    assert_eq!(part["next"], 3);
    assert_eq!(part["truncated"], true);
    let next = call(
        &mut tb,
        "read",
        json!({"path": "work/paging.txt", "offset": 3, "limit": 4}),
    );
    assert_eq!(next["content"], "文");
    assert_eq!(next["next"], 6);
    let head = call(
        &mut tb,
        "head",
        json!({"path": "work/paging.txt", "limit": 12}),
    );
    assert_eq!(head["content"], "中文内容");
    assert_eq!(head["truncated"], true);
    let tail = call(
        &mut tb,
        "tail",
        json!({"path": "work/paging.txt", "limit": 12}),
    );
    assert_eq!(tail["content"], "中文末行");
    assert_eq!(tail["truncated"], true);
    let found = call(
        &mut tb,
        "grep",
        json!({"pattern": "needle", "path": "work/paging.txt"}),
    );
    let matches = found["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0]["line"], 2);
    assert_eq!(matches[0]["column"], 30001);
    assert!(matches[0]["text"].as_str().unwrap().len() < 200);
    call(
        &mut tb,
        "write",
        json!({"path": "work/j.json", "content": "{\"a\":{\"b\":[10,20]},\"empty\":[],\"text\":\"中文\",\"missing\":null}"}),
    );
    assert_eq!(
        call(
            &mut tb,
            "json_read",
            json!({"path": "work/j.json", "pointer": "/a/b/1"})
        )["value"],
        20
    );
    assert_eq!(
        call(
            &mut tb,
            "json_read",
            json!({"path": "work/j.json", "pointer": "/empty"})
        )["value"],
        json!([])
    );
    assert_eq!(
        call(
            &mut tb,
            "json_read",
            json!({"path": "work/j.json", "pointer": "/text"})
        )["value"],
        "中文"
    );
    assert_eq!(
        call(
            &mut tb,
            "json_read",
            json!({"path": "work/j.json", "pointer": "/missing"})
        )["value"],
        Value::Null
    );
    assert!(
        call(
            &mut tb,
            "json_read",
            json!({"path": "work/j.json", "pointer": "/absent"})
        )
        .get("error")
        .is_some()
    );
    call(
        &mut tb,
        "write",
        json!({"path": "work/bad.json", "content": "{"}),
    );
    let bad = call(&mut tb, "json_read", json!({"path": "work/bad.json"}));
    assert!(bad.get("error").is_some());
    assert!(bad["error"].as_str().unwrap().contains("invalid JSON"));
    let binary = call(
        &mut tb,
        "lua_eval",
        json!({"code": "fs.write_bytes('bin/bad.bin', string.char(255, 254)); return true"}),
    );
    assert_eq!(binary["ok"], true);
    let invalid = call(&mut tb, "read", json!({"path": "bin/bad.bin"}));
    assert!(invalid["error"].as_str().unwrap().contains("invalid UTF-8"));
    // Intermediate data survives after Lua exits and is readable by file tools.
    let listed = call(&mut tb, "ls", json!({"path": "work"}));
    assert!(
        listed["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["name"] == "result.json")
    );
}

#[test]
fn json_browse_lists_structure_and_paginates() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut tb = toolbox("3x3", &["R"], &run_dir, ResearchLimits::default());
    let huge = "x".repeat(200);
    let document = json!({
        "alpha": {"beta": [10, 20, {"deep": true}]},
        "empty_obj": {},
        "empty_arr": [],
        "huge": huge,
        "slash/key~1": 7,
        "flag": false,
        "nothing": null
    });
    call(
        &mut tb,
        "write",
        json!({"path": "work/tree.json", "content": document.to_string()}),
    );
    let root = call(&mut tb, "json_browse", json!({"path": "work/tree.json"}));
    assert_eq!(root["type"], "object", "{root}");
    assert_eq!(root["count"], 7);
    assert_eq!(root["offset"], 0);
    assert_eq!(root["limit"], 40);
    assert_eq!(root["truncated"], false);
    let entries = root["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 7);
    let alpha = entries
        .iter()
        .find(|entry| entry["key"] == "alpha")
        .unwrap();
    assert_eq!(alpha["pointer"], "/alpha");
    assert_eq!(alpha["type"], "object");
    assert_eq!(alpha["count"], 1);
    let empty_obj = entries
        .iter()
        .find(|entry| entry["key"] == "empty_obj")
        .unwrap();
    assert_eq!(empty_obj["count"], 0);
    let empty_arr = entries
        .iter()
        .find(|entry| entry["key"] == "empty_arr")
        .unwrap();
    assert_eq!(empty_arr["type"], "array");
    assert_eq!(empty_arr["count"], 0);
    let huge_entry = entries.iter().find(|entry| entry["key"] == "huge").unwrap();
    assert_eq!(huge_entry["type"], "string");
    assert_eq!(huge_entry["truncated"], true);
    assert!(huge_entry.get("value").is_none());
    assert_eq!(huge_entry["preview"].as_str().unwrap().chars().count(), 80);
    let escaped = entries
        .iter()
        .find(|entry| entry["key"] == "slash/key~1")
        .unwrap();
    assert_eq!(escaped["pointer"], "/slash~1key~01");
    assert_eq!(escaped["value"], 7);
    let flag = entries.iter().find(|entry| entry["key"] == "flag").unwrap();
    assert_eq!(flag["value"], false);
    let nothing = entries
        .iter()
        .find(|entry| entry["key"] == "nothing")
        .unwrap();
    assert_eq!(nothing["type"], "null");
    assert_eq!(nothing["value"], Value::Null);

    let array = call(
        &mut tb,
        "json_browse",
        json!({"path": "work/tree.json", "pointer": "/alpha/beta"}),
    );
    assert_eq!(array["type"], "array");
    assert_eq!(array["count"], 3);
    let items = array["entries"].as_array().unwrap();
    assert_eq!(items[0]["index"], 0);
    assert_eq!(items[0]["pointer"], "/alpha/beta/0");
    assert_eq!(items[0]["value"], 10);
    assert_eq!(items[2]["type"], "object");
    assert_eq!(items[2]["pointer"], "/alpha/beta/2");
    assert_eq!(items[2]["count"], 1);
    let escaped_read = call(
        &mut tb,
        "json_browse",
        json!({"path": "work/tree.json", "pointer": "/slash~1key~01"}),
    );
    assert_eq!(escaped_read["value"], 7);

    call(
        &mut tb,
        "write",
        json!({"path": "work/list.json", "content": "[0,1,2,3,4,5,6,7,8,9]"}),
    );
    let page = call(
        &mut tb,
        "json_browse",
        json!({"path": "work/list.json", "offset": 3, "limit": 4}),
    );
    assert_eq!(page["count"], 10);
    assert_eq!(page["offset"], 3);
    assert_eq!(page["next"], 7);
    assert_eq!(page["truncated"], true);
    let page_entries = page["entries"].as_array().unwrap();
    assert_eq!(page_entries.len(), 4);
    assert_eq!(page_entries[0]["value"], 3);
    assert_eq!(page_entries[0]["pointer"], "/3");
    let last = call(
        &mut tb,
        "json_browse",
        json!({"path": "work/list.json", "offset": 8, "limit": 4}),
    );
    assert_eq!(last["truncated"], false);
    assert!(last.get("next").is_none());
    assert_eq!(last["entries"].as_array().unwrap().len(), 2);

    let missing = call(
        &mut tb,
        "json_browse",
        json!({"path": "work/tree.json", "pointer": "/missing"}),
    );
    assert!(
        missing["error"]
            .as_str()
            .unwrap()
            .contains("pointer not found")
    );
    call(
        &mut tb,
        "write",
        json!({"path": "work/bad.json", "content": "{"}),
    );
    let bad = call(&mut tb, "json_browse", json!({"path": "work/bad.json"}));
    assert!(bad["error"].as_str().unwrap().contains("invalid JSON"));

    let mut many = serde_json::Map::new();
    for index in 0..200 {
        many.insert(format!("key_{index:03}"), json!(index));
    }
    call(
        &mut tb,
        "write",
        json!({"path": "work/many.json", "content": Value::Object(many).to_string()}),
    );
    let bounded = call(
        &mut tb,
        "json_browse",
        json!({"path": "work/many.json", "limit": 100}),
    );
    assert!(
        bounded.to_string().len() <= 6000,
        "{}",
        bounded.to_string().len()
    );
    assert_eq!(bounded["truncated"], true);
    assert!(bounded["entries"].as_array().unwrap().len() < 100);
    assert!(bounded["next"].as_u64().unwrap() > 0);
}

#[test]
fn big_single_line_file_is_summarized_without_leaking_into_context() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R"], &run_dir, ResearchLimits::default());
    let workspace = player.workspace_dir().unwrap();
    fs::create_dir_all(workspace.join("data")).unwrap();
    let count = 140_000usize;
    let sum: u64 = count as u64 * (count as u64 + 1) / 2;
    let mut big = String::from("{\"items\":[");
    for i in 1..=count {
        if i > 1 {
            big.push(',');
        }
        big.push_str(&format!("{{\"v\":{i}}}"));
    }
    big.push_str("],\"last\":12345,\"marker\":\"CUBEX_UNIQUE_MARKER_7f3a9\"}");
    assert!(big.len() > 1024 * 1024);
    fs::write(workspace.join("data/big.json"), &big).unwrap();
    let script = r#"
local data = json.decode(fs.read("data/big.json"))
local sum = 0
for i = 1, #data.items do sum = sum + data.items[i].v end
assert(data.marker == "CUBEX_UNIQUE_MARKER_7f3a9")
fs.write("data/summary.json", json.encode({count = #data.items, sum = sum, last = data.last}))
return {count = #data.items, sum = sum, last = data.last}
"#;
    let mut answers = VecDeque::from([
        reply(vec![
            json!({"op": "write", "path": "scripts/sum.lua", "content": script}),
            json!({"op": "lua", "file": "scripts/sum.lua"}),
        ]),
        reply(vec![
            json!({"op": "json_read", "path": "data/big.json", "pointer": "/last"}),
        ]),
        reply(vec![
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}),
        ]),
    ]);
    let mut requests: Vec<Value> = Vec::new();
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            answers.pop_front().ok_or_else(|| "no answer".to_owned())
        },
        None::<i64>,
        None::<i64>,
    )
    .unwrap();
    assert_eq!(result["status"], "solved");
    let first = state_text(&requests[0]);
    assert!(!first.contains("definition_id"));
    assert!(!first.contains("CUBEX_UNIQUE_MARKER_7f3a9"));
    assert!(
        first.len() < 5000,
        "first request too large: {}",
        first.len()
    );
    let second = state_text(&requests[1]);
    assert!(second.contains(&sum.to_string()), "missing sum in {second}");
    assert!(second.contains("140000"));
    assert!(second.contains("12345"));
    assert!(!second.contains("CUBEX_UNIQUE_MARKER_7f3a9"));
    assert!(!second.contains(&"a".repeat(200)));
    assert!(!second.contains("while true"));
    assert!(
        second.len() < 12_000,
        "feedback too large: {}",
        second.len()
    );
    let third = state_text(&requests[2]);
    assert!(third.contains("12345"));
    assert!(!third.contains("CUBEX_UNIQUE_MARKER_7f3a9"));
    assert_eq!(
        read_json(&workspace.join("data/summary.json"))["sum"],
        json!(sum)
    );
}

#[test]
fn workspace_isolation_paths_and_quotas() {
    let temp = TempDir::new();
    let run_a = temp.path().join("game-a");
    let run_b = temp.path().join("game-b");
    fs::create_dir_all(&run_a).unwrap();
    fs::create_dir_all(&run_b).unwrap();
    fs::write(run_a.join("host.json"), "HOST_SECRET_ALPHA").unwrap();
    fs::write(run_b.join("host.json"), "HOST_SECRET_BETA").unwrap();
    let mut tb_a = toolbox("3x3", &["R"], &run_a, ResearchLimits::default());
    let mut tb_b = toolbox("3x3", &["U"], &run_b, ResearchLimits::default());
    call(
        &mut tb_a,
        "write",
        json!({"path": "same.txt", "content": "alpha-data"}),
    );
    call(
        &mut tb_b,
        "write",
        json!({"path": "same.txt", "content": "beta-data"}),
    );
    assert_eq!(
        call(&mut tb_a, "read", json!({"path": "same.txt"}))["content"],
        "alpha-data"
    );
    assert_eq!(
        call(&mut tb_b, "read", json!({"path": "same.txt"}))["content"],
        "beta-data"
    );
    // Traversal and absolute paths are rejected for file tools and Lua.
    for path in [
        "../host.json",
        "../../host.json",
        "C:/Windows/win.ini",
        "/etc/passwd",
        "work/../../host.json",
    ] {
        let read = call(&mut tb_a, "read", json!({"path": path}));
        assert!(read.get("error").is_some(), "read {path} must fail: {read}");
        let lua = call(
            &mut tb_a,
            "lua_eval",
            json!({"code": format!("return fs.read([=[{path}]=])")}),
        );
        assert!(
            lua.get("error").is_some(),
            "lua read {path} must fail: {lua}"
        );
        assert!(!read.to_string().contains("HOST_SECRET"));
        assert!(!lua.to_string().contains("HOST_SECRET"));
    }
    let require = call(
        &mut tb_a,
        "lua_eval",
        json!({"code": "return require('../host')"}),
    );
    assert!(require.get("error").is_some());
    let outside_write = call(
        &mut tb_a,
        "write",
        json!({"path": "../escape.txt", "content": "x"}),
    );
    assert!(outside_write.get("error").is_some());
    assert!(!run_a.join("escape.txt").exists());
    // puzzle/ is read-only for tools and Lua; host files stay unchanged.
    let current_before = fs::read(run_a.join("workspace/puzzle/current.json")).unwrap();
    for (op, fields) in [
        (
            "write",
            json!({"path": "puzzle/current.json", "content": "{}"}),
        ),
        ("mkdir", json!({"path": "puzzle/evil"})),
        (
            "edit",
            json!({"path": "puzzle/current.json", "old": "\"revision\": 0", "new": "\"revision\": 9"}),
        ),
    ] {
        let receipt = call(&mut tb_a, op, fields);
        assert!(
            receipt.get("error").is_some(),
            "{op} puzzle write must fail: {receipt}"
        );
    }
    let lua_write = call(
        &mut tb_a,
        "lua_eval",
        json!({"code": "return fs.write('puzzle/current.json', '{}')"}),
    );
    assert!(lua_write.get("error").is_some());
    assert_eq!(
        fs::read(run_a.join("workspace/puzzle/current.json")).unwrap(),
        current_before
    );
    // Exports contain no setup, solution, credentials or neighboring game data.
    let definition = fs::read_to_string(run_a.join("workspace/puzzle/definition.json")).unwrap();
    let current = fs::read_to_string(run_a.join("workspace/puzzle/current.json")).unwrap();
    let solved = fs::read_to_string(run_a.join("workspace/puzzle/solved.json")).unwrap();
    for text in [&definition, &current, &solved] {
        for needle in ["setup", "HOST_SECRET", "DEEPSEEK", "api_key", "beta-data"] {
            assert!(!text.contains(needle), "export leaked {needle}");
        }
    }
    // Junction pointing outside must be rejected; outside file stays intact.
    #[cfg(windows)]
    {
        let outside = temp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), "OUTSIDE_SECRET").unwrap();
        let link = run_a.join("workspace/link");
        let status = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&link)
            .arg(&outside)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if let Ok(status) = status
            && status.success()
        {
            let read = call(&mut tb_a, "read", json!({"path": "link/secret.txt"}));
            assert!(
                read.get("error").is_some(),
                "junction read must fail: {read}"
            );
            let lua = call(
                &mut tb_a,
                "lua_eval",
                json!({"code": "return fs.read('link/secret.txt')"}),
            );
            assert!(lua.get("error").is_some());
            assert_eq!(
                fs::read_to_string(outside.join("secret.txt")).unwrap(),
                "OUTSIDE_SECRET"
            );
            let _ = fs::remove_dir(&link);
        }
    }
    // Quota failure keeps existing data; normal small tasks still work.
    let limits = ResearchLimits {
        max_file_bytes: 16,
        max_files: 2,
        max_total_bytes: 24,
        ..ResearchLimits::default()
    };
    let mut small = toolbox("3x3", &["R"], &temp.path().join("quota"), limits);
    assert!(
        call(
            &mut small,
            "write",
            json!({"path": "a.txt", "content": "1234567890"})
        )
        .get("error")
        .is_none()
    );
    let too_big = call(
        &mut small,
        "write",
        json!({"path": "a.txt", "content": "abcdefghijklmnopq"}),
    );
    assert!(too_big.get("error").is_some());
    assert_eq!(
        call(&mut small, "read", json!({"path": "a.txt"}))["content"],
        "1234567890"
    );
    assert!(
        call(
            &mut small,
            "write",
            json!({"path": "b.txt", "content": "1234567890"})
        )
        .get("error")
        .is_none()
    );
    let third = call(
        &mut small,
        "write",
        json!({"path": "c.txt", "content": "x"}),
    );
    assert!(third.get("error").is_some());
    let append = call(
        &mut small,
        "write",
        json!({"path": "a.txt", "content": "xxxxxxxxxx", "append": true}),
    );
    assert!(append.get("error").is_some());
    assert_eq!(
        call(&mut small, "read", json!({"path": "a.txt"}))["content"],
        "1234567890"
    );
    let lua_big = call(
        &mut small,
        "lua_eval",
        json!({"code": "return fs.write('a.txt', string.rep('x', 40))"}),
    );
    assert!(lua_big.get("error").is_some());
    assert_eq!(
        call(&mut small, "read", json!({"path": "a.txt"}))["content"],
        "1234567890"
    );
    assert!(
        call(
            &mut small,
            "write",
            json!({"path": "b.txt", "content": "ok"})
        )
        .get("error")
        .is_none()
    );
    assert_eq!(
        call(&mut small, "lua_eval", json!({"code": "return 1 + 1"}))["returns"][0],
        2
    );
}

#[test]
fn lua_errors_limits_output_and_cancellation() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("errors");
    let mut tb = toolbox("3x3", &["R"], &run_dir, ResearchLimits::default());
    call(
        &mut tb,
        "write",
        json!({"path": "scripts/bad.lua", "content": "local a = 1\nlocal b = nil\nreturn b.c\n"}),
    );
    call(
        &mut tb,
        "write",
        json!({"path": "scripts/syntax.lua", "content": "local x = 1\nif then end\n"}),
    );
    let runtime = call(&mut tb, "lua", json!({"file": "scripts/bad.lua"}));
    assert!(runtime.get("error").is_some());
    assert_eq!(runtime["kind"], "runtime_error");
    assert_eq!(runtime["file"], "scripts/bad.lua");
    assert!(
        runtime["error"]
            .as_str()
            .unwrap()
            .contains("scripts/bad.lua:3")
    );
    assert!(runtime["line"].as_u64().is_some());
    let syntax = call(&mut tb, "lua", json!({"file": "scripts/syntax.lua"}));
    assert_eq!(syntax["kind"], "syntax_error");
    assert_eq!(syntax["file"], "scripts/syntax.lua");
    assert!(
        syntax["error"]
            .as_str()
            .unwrap()
            .contains("scripts/syntax.lua")
    );
    // A failed run still allows the next script to run.
    let ok = call(&mut tb, "lua_eval", json!({"code": "return 1 + 2"}));
    assert_eq!(ok["returns"][0], 3);

    // Time limit.
    let limits = ResearchLimits {
        time_ms: 80,
        memory_bytes: 1024 * 1024,
        output_bytes: 32,
        return_bytes: 32,
        max_read_bytes: 64,
        ..ResearchLimits::default()
    };
    let run_dir = temp.path().join("limits");
    let mut tb = toolbox("3x3", &["R"], &run_dir, limits);
    let outer = std::time::Instant::now();
    let timeout = call(&mut tb, "lua_eval", json!({"code": "while true do end"}));
    assert!(outer.elapsed() < Duration::from_secs(3));
    assert_eq!(timeout["kind"], "timeout", "{timeout}");
    let after_timeout = call(&mut tb, "lua_eval", json!({"code": "return 7"}));
    assert_eq!(after_timeout["returns"][0], 7);
    // Memory limit.
    let memory = call(
        &mut tb,
        "lua_eval",
        json!({"code": "local t = {} for i = 1, 100000 do t[i] = string.rep('x', 512) end return #t"}),
    );
    assert_eq!(memory["kind"], "memory_limit", "{memory}");
    let after_memory = call(&mut tb, "lua_eval", json!({"code": "return 8"}));
    assert_eq!(after_memory["returns"][0], 8);
    // Output and return truncation.
    let output = call(
        &mut tb,
        "lua_eval",
        json!({"code": "for i = 1, 100 do print('abcdef') end return string.rep('z', 200)"}),
    );
    assert_eq!(output["ok"], true);
    assert_eq!(output["truncated_output"], true);
    assert!(output["output"].as_str().unwrap().len() <= 32);
    assert_eq!(output["truncated_return"], true);
    // Oversized file read is rejected in Lua, normal work continues.
    let workspace = run_dir.join("workspace");
    fs::write(workspace.join("big.txt"), "x".repeat(200)).unwrap();
    let read_big = call(
        &mut tb,
        "lua_eval",
        json!({"code": "return fs.read('big.txt')"}),
    );
    assert!(read_big.get("error").is_some());
    let normal = call(&mut tb, "lua_eval", json!({"code": "return 42"}));
    assert_eq!(normal["ok"], true);
    assert_eq!(normal["returns"][0], 42);

    // Cancellation stops an infinite loop promptly and writes nothing after it.
    let run_dir = temp.path().join("cancel");
    let mut tb = toolbox("3x3", &["R"], &run_dir, ResearchLimits::default());
    let flag = Arc::new(AtomicBool::new(false));
    tb.set_cancel(flag.clone());
    let setter = flag.clone();
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        setter.store(true, Ordering::Relaxed);
    });
    let start = std::time::Instant::now();
    let cancelled = call(
        &mut tb,
        "lua_eval",
        json!({"code": "local n = 0 while true do n = n + 1 end fs.write('after.txt', 'x')"}),
    );
    handle.join().unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert_eq!(cancelled["kind"], "cancelled", "{cancelled}");
    assert!(!run_dir.join("workspace/after.txt").exists());
}

#[test]
fn run_loop_uses_research_feedback_and_keeps_twist_semantics() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R"], &run_dir, ResearchLimits::default());
    let bad = "local x = 1\nreturn missing.value\n";
    let mut answers = VecDeque::from([
        reply(vec![
            json!({"op": "write", "path": "scripts/step.lua", "content": bad}),
            json!({"op": "lua", "file": "scripts/step.lua"}),
        ]),
        reply(vec![
            json!({"op": "edit", "path": "scripts/step.lua", "old": "return missing.value", "new": "return 7"}),
            json!({"op": "lua", "file": "scripts/step.lua"}),
            json!({"op": "lua_eval", "code": "return {solved = true}"}),
        ]),
        reply(vec![
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}),
        ]),
    ]);
    let mut requests: Vec<Value> = Vec::new();
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            answers.pop_front().ok_or_else(|| "no answer".to_owned())
        },
        None::<i64>,
        None::<i64>,
    )
    .unwrap();
    assert_eq!(result["status"], "solved");
    assert_eq!(result["calls"], 3);
    assert_eq!(result["applied"], 1);
    assert_eq!(result["blocked"], 0);
    let first = state_text(&requests[0]);
    let second = state_text(&requests[1]);
    assert!(second.contains("scripts/step.lua"), "{second}");
    assert!(second.contains("scripts/step.lua:2"), "{second}");
    assert!(second.contains("runtime_error"), "{second}");
    // Research tools did not replace the last view image.
    assert_eq!(
        requests[0]["messages"][1]["content"][1],
        requests[1]["messages"][1]["content"][1]
    );
    assert!(state_json(&requests[1])["view"]["op"].is_string());
    assert_eq!(state_json(&requests[1])["view"]["op"], "sheet");
    // The fixed script reruns and the fake `solved=true` return does not end the game.
    let third = state_text(&requests[2]);
    assert!(third.contains("\"returns\":[7]"), "{third}");
    assert!(
        !state_json(&requests[2])["view"]["solved"]
            .as_bool()
            .unwrap()
    );
    assert!(!first.contains("definition_id"));
}

#[test]
fn run_live_uses_research_feedback_and_emits_receipts() {
    let temp = TempDir::new();
    let run_dir = temp.path().join("run");
    let mut player = player_research("3x3", &["R"], &run_dir, ResearchLimits::default());
    let bad = "return missing.value\n";
    let mut answers = VecDeque::from([
        reply(vec![
            json!({"op": "write", "path": "live.lua", "content": bad}),
            json!({"op": "lua", "file": "live.lua"}),
        ]),
        reply(vec![
            json!({"op": "edit", "path": "live.lua", "old": "missing.value", "new": "9"}),
            json!({"op": "lua", "file": "live.lua"}),
        ]),
        reply(vec![
            json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}),
        ]),
    ]);
    let mut requests: Vec<Value> = Vec::new();
    let mut messages = || Vec::new();
    let cancelled = || false;
    let mut events: Vec<LiveEvent> = Vec::new();
    let mut ask =
        |request: &Value, _on_stream: &mut dyn FnMut(StreamEvent)| -> Result<Value, String> {
            requests.push(request.clone());
            answers.pop_front().ok_or_else(|| "no answer".to_owned())
        };
    let mut emit = |event: LiveEvent| events.push(event);
    let mut hooks = LiveHooks {
        cancelled: &cancelled,
        messages: &mut messages,
        emit: &mut emit,
        ask: &mut ask,
    };
    let result = run_live(&mut player, &mut hooks, None::<i64>, None::<i64>).unwrap();
    assert_eq!(result["status"], "solved");
    assert_eq!(result["calls"], 3);
    assert_eq!(result["applied"], 1);
    assert_eq!(result["blocked"], 0);
    let second = state_text(&requests[1]);
    assert!(second.contains("live.lua"), "{second}");
    assert!(second.contains("live.lua:1"), "{second}");
    let third = state_text(&requests[2]);
    assert!(third.contains("\"returns\":[9]"), "{third}");
    assert!(
        events.iter().any(
            |event| matches!(event, LiveEvent::ToolCall { action, .. } if action["op"] == "lua")
        )
    );
    let solved_event = events
        .iter()
        .any(|event| matches!(event, LiveEvent::Done(value) if value["status"] == "solved"));
    assert!(solved_event);
}

#[test]
fn research_mode_is_opt_in_for_cli_prompt_registry_and_mcp() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_cubex-agent"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("--research"), "{help}");
    assert!(help.contains("research"), "{help}");

    let temp = TempDir::new();
    let visual_dir = temp.path().join("visual");
    fs::create_dir_all(&visual_dir).unwrap();
    let notes = Notebook::open(&visual_dir.join("notes.db"), "3x3", "test").unwrap();
    let visual = Player::new(table("3x3", &["R"]), notes, "3x3", visual_dir.clone()).unwrap();
    assert!(!visual.research_enabled());
    assert!(visual.workspace_dir().is_none());
    assert!(!visual.system().contains("lua_eval"));
    assert!(!visual.system().contains("puzzle/definition.json"));
    assert!(visual.system().contains("note_read(id)"));

    let mut visual_tb = Toolbox::new(
        table("3x3", &["R"]),
        Notebook::open(&visual_dir.join("notes2.db"), "3x3", "test").unwrap(),
        "3x3",
    );
    let denied = call(&mut visual_tb, "lua_eval", json!({"code": "return 1"}));
    assert_eq!(denied["error"], "unknown operation");
    assert!(!visual_tb.has_research());

    let research_dir = temp.path().join("research");
    let research = player_research("3x3", &["R"], &research_dir, ResearchLimits::default());
    assert!(research.research_enabled());
    assert!(research.workspace_dir().unwrap().ends_with("workspace"));
    assert!(research.system().contains("lua_eval"));
    assert!(research.system().contains("puzzle/definition.json"));
    assert!(research.system().contains("规则卡"));
    assert!(research.system().contains("json_browse"));
    assert!(research.system().contains("已确认:"));
    assert!(!visual.system().contains("规则卡"));

    // Shared registry: visual and MCP views never list research tools.
    let research_names = [
        "ls",
        "mkdir",
        "read",
        "write",
        "head",
        "tail",
        "grep",
        "json_read",
        "json_browse",
        "edit",
        "lua",
        "lua_eval",
    ];
    for spec in cubex::agent::tools::list() {
        assert!(!cubex::agent::tools::is_research_tool(spec.name));
        assert!(cubex::agent::tools::find(spec.name).is_some());
        assert!(cubex::agent::tools::find_for(true, spec.name).is_some());
    }
    for name in research_names {
        assert!(cubex::agent::tools::is_research_tool(name));
        assert!(cubex::agent::tools::find(name).is_none());
        assert!(cubex::agent::tools::find_for(false, name).is_none());
        assert!(cubex::agent::tools::find_for(true, name).is_some());
        assert!(
            cubex::agent::tools::list_for(false)
                .iter()
                .all(|tool| tool.name != name)
        );
        assert!(
            cubex::agent::tools::list_for(true)
                .iter()
                .any(|tool| tool.name == name)
        );
    }
    let prompt = cubex::agent::tools::prompt("3x3");
    assert!(!prompt.contains("lua_eval"));
    assert!(prompt.contains("note_read(id)"));
}

#[test]
fn end_to_end_demo_runs_same_script_on_two_games() {
    let script = include_str!("../examples/research/demo.lua");
    let cases = [("R", "R'", "A", 1usize), ("U", "U'", "B", 1usize)];
    let mut script_contents = Vec::new();
    for (setup, expected, axis, region) in cases {
        let temp = TempDir::new();
        let run_dir = temp.path().join(format!("demo-{setup}"));
        let mut tb = toolbox("3x3", &[setup], &run_dir, ResearchLimits::default());
        let written = call(
            &mut tb,
            "write",
            json!({"path": "scripts/demo.lua", "content": script}),
        );
        assert!(written.get("error").is_none(), "{written}");
        let first = call(&mut tb, "lua", json!({"file": "scripts/demo.lua"}));
        assert_eq!(first["ok"], true, "{first}");
        let summary = &first["returns"][0];
        assert_eq!(summary["next"], expected, "{summary}");
        assert_eq!(summary["revision"], 0);
        assert_eq!(summary["solved"], false);
        assert!(!summary["reason"].as_str().unwrap().is_empty());
        let workspace = run_dir.join("workspace");
        let saved = read_json(&workspace.join("summary.json"));
        assert_eq!(saved["next"], expected);
        let tutorial = format!(
            "# Tutorial\n judgement: {}\n direction: inverse of host setup {setup}\n operation: twist axis {axis} region {region} degrees -90 ({expected})\n",
            summary["reason"].as_str().unwrap()
        );
        call(
            &mut tb,
            "write",
            json!({"path": "tutorial.md", "content": tutorial}),
        );
        let turn = call(
            &mut tb,
            "twist",
            json!({"axis": axis, "region": region, "degrees": -90}),
        );
        assert_eq!(turn["outcome"], "applied", "{turn}");
        assert_eq!(turn["solved"], true);
        let solved = read_json(&workspace.join("puzzle/solved.json"));
        let current = read_json(&workspace.join("puzzle/current.json"));
        assert_eq!(current["solved"], true);
        assert_eq!(current["revision"], 1);
        assert_eq!(current["state"]["faces"], solved["state"]["faces"]);
        // Re-read the final script and tutorial; run the script once more.
        let script_after = fs::read_to_string(workspace.join("scripts/demo.lua")).unwrap();
        assert_eq!(script_after, script);
        script_contents.push(script_after);
        let tutorial_after = fs::read_to_string(workspace.join("tutorial.md")).unwrap();
        assert!(tutorial_after.contains(expected));
        assert!(tutorial_after.contains("judgement:"));
        let after = call(&mut tb, "lua", json!({"file": "scripts/demo.lua"}));
        assert_eq!(after["ok"], true, "{after}");
        assert_eq!(after["returns"][0]["next"], "none");
        assert_eq!(after["returns"][0]["revision"], 1);
        assert_eq!(read_json(&workspace.join("summary.json"))["next"], "none");
    }
    assert_eq!(script_contents[0], script_contents[1]);
}
