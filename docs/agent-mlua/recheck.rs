// Copy into tests/ for an independent review, then filter by review_.
// See ACCEPTANCE.md for the invocation and expected results.
include!("agent_research.rs");

#[test]
fn review_puppet_snapshot_without_history() {
    let tmp = TempDir::new();
    let home = Board::load(1);
    let moved = home.attempt(&"u".to_string()).unwrap();
    let t = Table::from_boards(home, moved, 256).unwrap();
    let notes = Notebook::open(&tmp.path().join("notes.db"), "puppet", "review").unwrap();
    let mut tb = Toolbox::new(t, notes, "puppet");
    tb.enable_research(tmp.path(), "puppet", ResearchLimits::default())
        .unwrap();
    let path = tmp.path().join("workspace/puzzle");
    let live = read_json(&path.join("current.json"));
    let home = read_json(&path.join("solved.json"));
    assert_eq!(live["solved"], false);
    assert_ne!(
        live["state"]["snapshot"]["parts"],
        home["state"]["snapshot"]["parts"]
    );
    assert!(
        live["state"]["discrete"]["stickers"] != home["state"]["discrete"]["stickers"],
        "u moved real pieces but discrete stickers are solved"
    );
}

#[test]
fn review_puppet_directed_roundtrip() {
    let tmp = TempDir::new();
    let mut tb = toolbox(
        "puppet",
        &["u", "R2", "R2'"],
        tmp.path(),
        ResearchLimits::default(),
    );
    let v = call(
        &mut tb,
        "json_read",
        json!({"path":"puzzle/current.json","pointer":"/state/discrete"}),
    );
    let share = include_str!("../crates/cubex-twistylab/tests/puppet.code");
    let m = cubex_twistylab::import_solved(share).unwrap();
    let m = m.attempt(&m.named("u")).unwrap();
    assert_eq!(v["value"]["stickers"], json!(m.slot_stickers()));
    assert_eq!(v["value"]["bundles"], json!(m.groups()));
    let d = read_json(&tmp.path().join("workspace/puzzle/definition.json"));
    println!(
        "R motion {} strict {} paths {}",
        d["assembly"]["moves"]["R"],
        d["assembly"]["strict_moves"]["R"],
        d["discrete"]["turns"]["R2"]
    );
}

#[test]
fn review_final_write_failure() {
    let tmp = TempDir::new();
    let mut player = player_research("3x3", &["R"], tmp.path(), ResearchLimits::default());
    let path = tmp.path().join("workspace/puzzle/current.json");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let result = run(
        &mut player,
        |_| {
            Ok(reply(vec![
                json!({"op":"twist","axis":"A","region":1,"degrees":-90}),
            ]))
        },
        30,
        30,
    );
    if result.is_err() {
        return;
    }
    let events = read_json(&tmp.path().join("001/events.json"));
    println!("final {result:?} events {events}");
    assert!(
        events.to_string().contains("export failed")
            || result.unwrap().to_string().contains("export failed")
            || path.is_file(),
        "missing final state, no diagnostic"
    );
}

#[test]
fn review_no_image_stop() {
    let tmp = TempDir::new();
    let mut player = player_research("3x3", &["R"], tmp.path(), ResearchLimits::default());
    let result = run(
        &mut player,
        |_| {
            Ok(reply(vec![
                json!({"op":"twist","axis":"A","region":1,"degrees":-90,"image":false}),
                json!({"op":"twist","axis":"B","region":1,"degrees":90}),
            ]))
        },
        30,
        30,
    )
    .unwrap();
    println!("result {result}");
    assert!(
        player.is_solved() && result["applied"] == 1,
        "turn executed after solved"
    );
}

#[test]
fn review_next_in_feedback() {
    let tmp = TempDir::new();
    let mut player = player_research("3x3", &["R"], tmp.path(), ResearchLimits::default());
    let mut requests = vec![];
    run(
        &mut player,
        |req| {
            requests.push(req.clone());
            if requests.len() == 1 {
                Ok(reply(vec![
                    json!({"op":"write","path":"long.txt","content":"x".repeat(9000)}),
                    json!({"op":"read","path":"long.txt"}),
                ]))
            } else {
                Ok(reply(vec![
                    json!({"op":"twist","axis":"A","region":1,"degrees":-90}),
                ]))
            }
        },
        60,
        60,
    )
    .unwrap();
    let feedback = state_json(&requests[1]);
    let page = &feedback["feedback"][1];
    let part = page["content"].as_str().expect("no usable page content");
    assert!(!part.is_empty());
    if part.len() < 9000 {
        assert_eq!(page["truncated"], true);
        assert_eq!(page["next"], part.len());
    }
}

#[test]
fn review_bagua_lua() {
    let tmp = TempDir::new();
    let mut tb = toolbox("bagua", &["A0L1"], tmp.path(), ResearchLimits::default());
    println!(
        "expanded bytes {}",
        fs::metadata(tmp.path().join("workspace/puzzle/expanded.json"))
            .unwrap()
            .len()
    );
    let lua = call(
        &mut tb,
        "lua_eval",
        json!({"code":"local e=json.decode(fs.read('puzzle/expanded.json')); return #e.parts, e.definition_id"}),
    );
    println!("{lua}");
    assert_eq!(lua["returns"][0], 146);
}

#[test]
fn review_expanded_identity() {
    let tmp = TempDir::new();
    let _tb = toolbox("skewb", &[], tmp.path(), ResearchLimits::default());
    let d = tmp.path().join("workspace/puzzle");
    let id = read_json(&d.join("current.json"))["definition_id"].clone();
    assert_eq!(read_json(&d.join("expanded.json"))["definition_id"], id);
}

#[test]
fn review_puppet_public_direction() {
    let tmp = TempDir::new();
    let mut tb = toolbox("puppet", &["u"], tmp.path(), ResearchLimits::default());
    let d = read_json(&tmp.path().join("workspace/puzzle/definition.json"));
    let motion = &d["assembly"]["moves"]["R"]["motion"];
    let degrees = motion["degrees"].as_f64().unwrap();
    let public = motion["twist_degrees"].as_f64().unwrap_or(degrees);
    let exported = call(
        &mut tb,
        "twist",
        json!({"axis":"B","region":1,"degrees":public}),
    );
    println!("R {motion} => {exported}");
    if exported["outcome"] != "applied" {
        let opposite = call(
            &mut tb,
            "twist",
            json!({"axis":"B","region":1,"degrees":-public}),
        );
        println!("opposite sign => {opposite}");
    }
    assert_eq!(exported["outcome"], "applied");
}

#[test]
fn review_two_live_suggestions() {
    for setup in ["R", "U"] {
        let tmp = TempDir::new();
        let mut player = player_research("3x3", &[setup], tmp.path(), ResearchLimits::default());
        let mut round = 0;
        let script = include_str!("../examples/research/demo.lua");
        let result = run(
            &mut player,
            |req| {
                round += 1;
                if round == 1 {
                    return Ok(reply(vec![
                        json!({"op":"write","path":"demo.lua","content":script}),
                        json!({"op":"lua","file":"demo.lua"}),
                    ]));
                }
                assert_eq!(round, 2);
                let state = state_json(req);
                let summary = &state["feedback"][1]["returns"][0];
                let axis = match summary["next"].as_str().unwrap() {
                    "R'" => "A",
                    "U'" => "B",
                    _ => panic!("bad suggestion"),
                };
                let text = format!(
                    "{} / {} / twist {axis} region 1 -90 degrees",
                    summary["reason"], summary["next"]
                );
                Ok(reply(vec![
                    json!({"op":"write","path":"tutorial.md","content":text}),
                    json!({"op":"twist","axis":axis,"region":1,"degrees":-90}),
                ]))
            },
            100,
            100,
        )
        .unwrap();
        assert_eq!(result["status"], "solved");
        assert_eq!(result["applied"], 1);
        let root = tmp.path().join("workspace");
        assert!(
            fs::read_to_string(root.join("tutorial.md"))
                .unwrap()
                .contains(&format!("{setup}'"))
        );
        assert_eq!(read_json(&root.join("puzzle/current.json"))["solved"], true);
    }
}
