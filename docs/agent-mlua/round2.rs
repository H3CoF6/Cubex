// Run from tests/ beside the implementation's shared fixtures. See ACCEPTANCE.md.
include!("agent_research.rs");

#[test]
fn verify_raw_action() {
    let mut failures = Vec::new();
    for (puzzle, setup, name) in [("puppet", "u", "R"), ("bagua", "A0L1", "A2L2")] {
        let tmp = TempDir::new();
        let mut tb = toolbox(puzzle, &[setup], tmp.path(), ResearchLimits::default());
        let def = read_json(&tmp.path().join("workspace/puzzle/definition.json"));
        let action = &def["assembly"]["moves"][name]["action"];
        for op in ["hold", "twist"] {
            let result = call(&mut tb, op, action.clone());
            if result.get("error").is_some() || (op == "twist" && result["outcome"] != "applied") {
                failures.push(format!("{puzzle} {name} {op} {action} => {result}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn verify_puppet_pose_walk() {
    use cubex_core::mechanism::Motion;
    let share = include_str!("../crates/cubex-twistylab/tests/puppet.code");
    let mut discrete = cubex_twistylab::import_solved(share).unwrap();
    let home = Board::load(1);
    let mut board = home.clone();
    let mut rng = fastrand::Rng::with_seed(241);
    let mut trail = Vec::new();
    let mut last = String::new();
    for step in 1..=128 {
        let mut choices = Vec::new();
        for name in home.grips().keys() {
            let count = if name.contains('2') { 8 } else { 4 };
            let signed = if name.ends_with('\'') { count } else { -count };
            let motion = Motion {
                name: name.chars().take(2).collect(),
                steps: Some(signed),
            };
            let geo = board.attempt(name);
            let disc = discrete.attempt(&motion);
            assert_eq!(geo.is_some(), disc.is_some(), "{step} {name}");
            if let (Some(g), Some(d)) = (geo, disc) {
                choices.push((name.clone(), g, d));
            }
        }
        if choices.iter().any(|(n, _, _)| n[..1] != last) {
            choices.retain(|(n, _, _)| n[..1] != last);
        }
        let (name, g, d) = choices.swap_remove(rng.usize(..choices.len()));
        last = name[..1].to_string();
        trail.push(name);
        board = g;
        discrete = d;
        let v = cubex::research::puzzle::assemble_state("puppet", "check", &home, &board, step)
            .unwrap_or_else(|e| panic!("{trail:?} {e}"));
        let actual = &v["state"]["discrete"];
        assert_eq!(
            actual["stickers"],
            json!(discrete.slot_stickers()),
            "step {step}: {trail:?}"
        );
        assert_eq!(
            actual["bundles"],
            json!(discrete.groups()),
            "step {step}: {trail:?}"
        );
    }
}

#[test]
fn verify_live_finish_without_image() {
    for fail in [false, true] {
        let tmp = TempDir::new();
        let mut player = player_research("3x3", &["R"], tmp.path(), ResearchLimits::default());
        let current = tmp.path().join("workspace/puzzle/current.json");
        if fail {
            fs::remove_file(&current).unwrap();
            fs::create_dir(&current).unwrap();
        }
        let mut hooks = LiveHooks {
            cancelled: &|| false,
            messages: &mut Vec::new,
            emit: &mut |_| {},
            ask: &mut |_, _| {
                Ok(reply(vec![
                    json!({"op":"twist","axis":"A","region":1,"degrees":-90,"image":false}),
                    json!({"op":"twist","axis":"B","region":1,"degrees":90}),
                ]))
            },
        };
        let result = run_live(&mut player, &mut hooks, 30, 30).unwrap();
        assert_eq!(result["applied"], 1);
        assert_eq!(result["status"], "solved");
        assert!(player.is_solved());
        assert_eq!(result["export_error"].is_string(), fail);
        let ev = read_json(&tmp.path().join("001/events.json"));
        assert_eq!(ev[0]["receipt"]["export_error"].is_string(), fail);
        if !fail {
            assert_eq!(read_json(&current)["solved"], true);
        }
    }
}
