use super::*;
use cubex_core::{
    Outcome,
    assembly::{Assembly, LayerTurn, Part},
    geometry::Solid,
};
use glam::{DQuat, DVec3 as V};
use scene::Scene;

fn play(app: &mut Cubex, name: &str) {
    app.enqueue_user(name.into());
    app.tick(0.);
    app.tick(1.);
    assert!(app.animation.is_none());
}

#[test]
fn puppet_paths_from_same_state() {
    let mut app = Cubex::default();
    for name in ["R", "R2", "R'", "R2'"] {
        app.select_cube(1);
        play(&mut app, "u");
        assert!(!app.session.is_solved());
        let before = app.session.observe();
        play(&mut app, name);
        let event = app.session.events().last().unwrap();
        if name.ends_with('\'') {
            assert_eq!(event.outcome, Outcome::Blocked);
            assert!(matches!(app.blocked, Some((_, Block::Contact { .. }))));
            for (a, b) in before.iter().zip(app.session.observe()) {
                assert_eq!(a.solid, b.solid);
            }
        } else {
            assert_eq!(event.outcome, Outcome::Applied);
            play(&mut app, &format!("{name}'"));
        }
        play(&mut app, "u'");
        assert!(app.session.is_solved());
    }
}

#[test]
fn puppet_keyboard_rebounds_to_last_stop_and_replays() {
    let mut app = Cubex::default();
    app.select_cube(1);
    play(&mut app, "u");
    play(&mut app, "f'");
    let expected = app.session.puzzle().attempt(&"R".into()).unwrap();
    assert!(expected.attempt(&"R".into()).is_none());
    app.phase = Phase::Playing;
    app.enqueue_user("R2".into());
    app.tick(0.);
    let a = app.animation.as_ref().unwrap();
    let (out, back) = (a.duration, a.rebound);
    assert!(out > 0. && back > 0.);
    app.tick(out * 0.5);
    assert!(app.blocked.is_none());
    app.tick(out);
    let peak = app.preview.as_ref().unwrap().1.to_degrees();
    assert!((peak + 148.633).abs() < 0.001);
    assert!(matches!(app.blocked, Some((_, Block::Contact { .. }))));
    app.tick(out + back * 0.5);
    assert!((peak..-90.).contains(&app.preview.as_ref().unwrap().1.to_degrees()));
    app.tick(1.);
    assert_eq!(app.user_moves, ["R"]);
    assert_eq!(app.session.events().len(), 3);
    let mut replay = Session::new(Board::load(1));
    for event in app.session.events() {
        assert_eq!(replay.play(event.action.clone()), event);
    }
    for ((a, b), c) in app
        .session
        .observe()
        .iter()
        .zip(expected.observe())
        .zip(replay.observe())
    {
        assert_eq!(a.solid, b.solid);
        assert_eq!(a.solid, c.solid);
    }
}

#[test]
fn puppet_queue_continues_from_the_stop_at_contact() {
    let mut app = Cubex::default();
    app.select_cube(1);
    play(&mut app, "u");
    play(&mut app, "f");
    play(&mut app, "r");
    app.phase = Phase::Playing;
    for name in ["r2'", "f'", "u'"] {
        app.enqueue_user(name.into());
    }
    for frame in 0..=3 {
        app.tick(frame as f64);
    }
    assert_eq!(app.user_moves, ["r'", "f'", "u'"]);
    assert!(app.session.is_solved());
    assert!(app.phase == Phase::Solved);
}

#[test]
fn puppet_drag_clamps_only_at_contact_and_can_reverse() {
    let mut app = Cubex::default();
    app.select_cube(1);
    play(&mut app, "u");
    play(&mut app, "f'");
    app.cam.q = DQuat::IDENTITY;
    let scene = Scene::new(
        &app.session.observe(),
        app.cam,
        Pos2::ZERO,
        80.,
        None,
        &scene::PALETTE,
    );
    let hit = scene.pick(egui::pos2(80., 0.)).unwrap();
    app.drag = Some(Drag {
        start: Pos2::ZERO,
        hit: Some(hit),
        locked: None,
    });
    app.drag_turn(hit, -Vec2::Y * 100., 80., false);
    let (path, angle) = app.preview.as_ref().unwrap();
    assert_eq!(path.name, "R");
    assert_eq!(angle.to_degrees(), -90.);
    assert!(app.blocked.is_none());
    app.drag_turn(hit, -Vec2::Y * 50., 80., true);
    assert_eq!(app.preview.as_ref().unwrap().1.to_degrees(), -90.);
    assert!(app.blocked.is_none());
    app.drag_turn(hit, -Vec2::Y * 200., 80., true);
    assert!((app.preview.as_ref().unwrap().1.to_degrees() + 148.633).abs() < 0.001);
    assert!(app.blocked.is_some());
    app.drag_turn(hit, Vec2::Y * 90., 80., false);
    assert_eq!(app.preview.as_ref().unwrap().0.name, "R'");
    app.drag_turn(hit, -Vec2::Y * 120., 80., true);
    app.drag = None;
    app.release_drag(0.);
    app.tick(1.);
    assert_eq!(app.session.events().last().unwrap().action, "R");
    play(&mut app, "R'");
    play(&mut app, "f");
    play(&mut app, "u'");
    assert!(app.session.is_solved());
}

#[test]
fn puppet_bandaged_corner_drags_as_one_piece() {
    let board = Board::load(1);
    for cam in [
        Camera::default(),
        Camera {
            q: DQuat::IDENTITY,
            zoom: 1.,
        },
    ] {
        let scene = Scene::new(
            &board.observe(),
            cam,
            Pos2::ZERO,
            80.,
            None,
            &scene::PALETTE,
        );
        for x in [0., 1.] {
            let hit = scene
                .pick(Pos2::ZERO + cam.vector(V::new(x, 1., 1.5)) * 80.)
                .unwrap();
            let delta = cam.vector(V::Y) * 40.;
            let lock = DragAxis::pick(&board, hit, cam, delta, false).unwrap();
            let name = lock
                .name(&board, hit, lock.tangent.dot(delta) > 0., false)
                .unwrap();
            assert_eq!(name, "r");
            assert!(board.plan(&name).unwrap().moving.contains(&hit.part));
        }
    }
}

#[test]
fn wall_drag_and_keyboard_round_trip() {
    let mut app = Cubex::default();
    app.select_cube(2);
    let cam = Camera::default();
    let origin = egui::pos2(240., 240.);
    let parts = app.session.observe();
    let scene = Scene::new(&parts, cam, origin, 300., None, &scene::PALETTE);
    let hit = scene
        .pick(origin + cam.vector(V::new(-0.41, 0.24, 0.5)) * 300.)
        .unwrap();
    let (axis, dir) = hit
        .drag_axis(
            cam,
            cam.vector(V::Y) * 50.,
            &app.session.puzzle().drag_axes(),
        )
        .unwrap();
    let name = app
        .session
        .puzzle()
        .drag_name(axis, hit.point, dir.dot(cam.vector(V::Y)) > 0., false)
        .unwrap();
    assert_eq!(name, "A0L0");
    let path = app.session.puzzle().plan(&name).unwrap();
    assert!(path.moving.contains(&hit.part));
    play(&mut app, &name);
    assert!(!app.session.is_solved());
    let back = app
        .session
        .puzzle()
        .key(Turn::parse("L").unwrap(), false)
        .unwrap();
    assert_eq!(back, "A0L0'");
    play(&mut app, &back);
    assert!(app.session.is_solved());
}

#[test]
fn scramble_and_switch() {
    fastrand::seed(42);
    let mut app = Cubex::default();
    // Keep the assertion independent of the user's saved appearance prefs.
    app.settings.appearance.scramble_ratio = 0.75;
    for i in 0..board::BUILTIN_CUBES {
        app.select_cube(i);
        app.scramble();
        let expected = (app.session.puzzle().part_count() * 3 / 4).max(20) * 3;
        app.tick(10.);
        let start = std::time::Instant::now();
        while app.scramble_moves.len() < expected / 2 {
            app.tick(11.);
            assert!(start.elapsed().as_secs() < 30);
            std::thread::yield_now();
        }
        assert_eq!(app.scramble_moves.len(), expected / 2);
        assert!(app.preview.is_some());
        app.tick(11.999);
        assert!(app.phase == Phase::Scrambling && app.started_at.is_none());
        while app.phase == Phase::Scrambling {
            app.tick(12.);
            assert!(start.elapsed().as_secs() < 30);
            std::thread::yield_now();
        }
        assert_eq!(app.session.events().len(), expected);
        assert_eq!(app.started_at, Some(12.));
        assert!(app.preview.is_none());
        assert_eq!(app.scramble_moves.len(), expected);
        if i == 0 {
            assert_eq!(expected, 60);
        } else if i == 3 {
            assert!(expected > 60);
        }
        assert!(app.phase == Phase::Playing);
        assert!(!app.session.is_solved());
        for name in app.scramble_moves.clone().iter().rev() {
            let inverse = name
                .strip_suffix('\'')
                .map(String::from)
                .unwrap_or_else(|| format!("{name}'"));
            play(&mut app, &inverse);
        }
        assert!(app.session.is_solved());
        app.scramble();
        app.tick(0.);
        app.solve_reset();
        assert!(app.animation.is_none() && app.queue.is_empty() && app.session.is_solved());
    }
}

#[test]
fn compound_part_picks_and_rotates_about_offset_pivot() {
    fn cell(x: f64, y: f64) -> Solid {
        let mut s = Solid::cube(0.4);
        for f in &mut s.0 {
            for p in &mut f.vertices {
                *p += V::new(x, y, 0.);
            }
        }
        s
    }
    let part = |cells: Vec<Solid>| Part {
        logical: cells.clone(),
        collision: cells.clone(),
        surface: cells,
    };
    let a = Assembly::new(
        vec![
            part(vec![cell(1., 1.), cell(2., 1.)]),
            part(vec![cell(-2., -2.)]),
        ],
        [(
            "T".into(),
            LayerTurn {
                axis: V::Z,
                pivot: V::X,
                min: -1.,
                max: 1.,
                angle: std::f64::consts::FRAC_PI_2,
            },
        )]
        .into(),
    )
    .unwrap();
    let board = Board::Puppet(a);
    let path = board.plan("T").unwrap();
    let angle = path.angle;
    let cam = Camera {
        q: DQuat::IDENTITY,
        zoom: 1.,
    };
    let scene = Scene::new(
        &board.observe(),
        cam,
        Pos2::ZERO,
        60.,
        Some(&(path, angle)),
        &scene::PALETTE,
    );
    let after = board.attempt(&"T".to_string()).unwrap().observe();
    for (sub, s) in after.iter().take(2).enumerate() {
        let hit = scene
            .pick(Pos2::ZERO + cam.vector(s.solid.center()) * 60.)
            .unwrap();
        assert_eq!((hit.part, hit.sub), (0, sub));
    }
}

#[test]
fn wallcube_exterior_stays_in_front() {
    let parts = Board::load(2).observe();
    let origin = egui::pos2(1248.4, 712.3);
    for i in 0..32 {
        let q = DQuat::from_rotation_z(0.22)
            * DQuat::from_rotation_x(if i % 2 == 0 { -0.55 } else { 0.55 })
            * DQuat::from_rotation_y(2.5 + i as f64 * 0.21);
        let cam = Camera { q, zoom: 1. };
        let scene = Scene::new(&parts, cam, origin, 510., None, &scene::PALETTE);
        for part in &parts {
            for f in &part.solid.0 {
                if f.sticker.is_none() || (q * f.normal).z < 0.1 {
                    continue;
                }
                let center = f.vertices.iter().sum::<V>() / f.vertices.len() as f64;
                let hit = scene.pick(origin + cam.vector(center) * 510.).unwrap();
                assert_eq!(hit.part, part.part);
                assert!(hit.point.distance(center) < 1e-5);
            }
        }
    }
}

#[test]
fn puppet_front_seams_follow_rigid_pieces() {
    let parts = Board::load(1).observe();
    let cam = Camera {
        q: DQuat::IDENTITY,
        zoom: 1.,
    };
    let scene = Scene::new(
        &parts,
        cam,
        egui::pos2(200., 200.),
        80.,
        None,
        &scene::PALETTE,
    );
    let image = tiny_skia::Pixmap::decode_png(&scene.png(480).unwrap()).unwrap();
    // The upper right 2x2 patch is one piece. The tile to its left is separate.
    let blue = image.pixel(200, 120).unwrap();
    assert!(blue.blue() > 150);
    assert_eq!(image.pixel(240, 120).unwrap(), blue);
    assert_ne!(image.pixel(160, 120).unwrap(), blue);
}

#[test]
fn puppet_turns_reveal_covered_white_edge() {
    let board = Board::load(1)
        .attempt(&"u".into())
        .unwrap()
        .attempt(&"R".into())
        .unwrap();
    let cam = Camera {
        q: DQuat::from_rotation_x(-std::f64::consts::FRAC_PI_2),
        zoom: 1.,
    };
    let origin = egui::pos2(240., 240.);
    let scene = Scene::new(&board.observe(), cam, origin, 80., None, &scene::PALETTE);
    let point = V::new(0., -1.5, -1.);
    let pixel = origin + cam.vector(point) * 80.;
    assert!(scene.pick(pixel).unwrap().point.distance(point) < 1e-5);
    let image = tiny_skia::Pixmap::decode_png(&scene.png(480).unwrap()).unwrap();
    let color = image.pixel(pixel.x as u32, pixel.y as u32).unwrap();
    assert!(color.red() > 190 && color.green() > 190 && color.blue() > 190);
}

#[test]
fn bagua_tracks_middle_layer_frame() {
    let board = Board::load(3);
    let parts = board.observe();
    assert_eq!(parts.len(), 146);
    assert_eq!(
        parts
            .iter()
            .filter(|p| p.trigram_rotation.is_some()
                && p.solid
                    .0
                    .iter()
                    .any(|f| f.sticker.is_some() && f.vertices.len() == 8))
            .count(),
        6
    );
    for name in board.scramble_options() {
        let path = board.plan(&name).unwrap();
        assert!((path.angle.abs() - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
    }
    let moved = board.attempt(&"A0L1".into()).unwrap();
    let frame = moved.frame();
    assert!((frame * V::Y).z.abs() > 0.7);
    let cam = Camera {
        q: frame.inverse(),
        zoom: 1.,
    };
    let origin = egui::pos2(300., 300.);
    let parts = moved.observe();
    let scene = Scene::new(&parts, cam, origin, 500., None, &scene::PALETTE);
    let hit = scene.pick(origin).unwrap();
    let (axis, dir) = hit
        .drag_axis(cam, egui::vec2(50., 0.), &moved.drag_axes())
        .unwrap();
    assert_eq!(axis, 1);
    let name = moved.drag_name(axis, hit.point, dir.x > 0., false).unwrap();
    assert_eq!(name, "A2L1'");
    assert!(moved.plan(&name).unwrap().moving.contains(&hit.part));
    let restored = moved.attempt(&"A0L1'".into()).unwrap();
    assert!(matches!(restored,Board::Bagua(a) if a.is_home()));
}

fn invert_move(name: &str) -> String {
    match name.strip_suffix('\'') {
        Some(base) => base.to_string(),
        None => format!("{name}'"),
    }
}

#[test]
fn pcubes_classics_offer_direct_drag_moves() {
    let cam = Camera::default();
    let origin = egui::pos2(300., 300.);
    let expected_palette = [6, 4, 12, 4, 6, 1, 1, 6, 6];
    for (offset, expect) in expected_palette.into_iter().enumerate() {
        let index = 4 + offset;
        let board = Board::load(index);
        let palette = board.palette().unwrap();
        assert_eq!(palette.len(), expect, "{index}");
        let colors: Vec<_> = palette
            .into_iter()
            .map(|[r, g, b]| egui::Color32::from_rgb(r, g, b))
            .collect();
        let parts = board.observe();
        assert!(!parts.is_empty(), "{index}");
        assert!(board.is_solved(), "{index}");
        let scene = Scene::new(&parts, cam, origin, 160., None, &colors);
        let mut found = false;
        'surfaces: for surface in &parts {
            for face in &surface.solid.0 {
                if face.sticker.is_none() || (cam.q * face.normal).z < 0.25 {
                    continue;
                }
                let center = face.vertices.iter().sum::<V>() / face.vertices.len() as f64;
                let screen = origin + cam.vector(center) * 160.;
                let Some(hit) = scene.pick(screen) else {
                    continue;
                };
                if hit.part != surface.part || hit.point.distance(center) > 1e-4 {
                    continue;
                }
                for delta in [
                    egui::vec2(60., 0.),
                    egui::vec2(-60., 0.),
                    egui::vec2(0., 60.),
                    egui::vec2(0., -60.),
                    egui::vec2(60., 60.),
                    egui::vec2(60., -60.),
                ] {
                    let Some((axis, tangent)) = hit.drag_axis(cam, delta, &board.drag_axes())
                    else {
                        continue;
                    };
                    let positive = tangent.dot(delta) > 0.;
                    let Some(name) = board.drag_name(axis, hit.point, positive, false) else {
                        continue;
                    };
                    let Ok(path) = board.plan(&name) else {
                        continue;
                    };
                    assert!(path.moving.contains(&hit.part), "{index} {name}");
                    let moved = board.attempt(&name).unwrap();
                    let back = moved.attempt(&invert_move(&name)).unwrap();
                    assert!(back.is_solved(), "{index} {name}");
                    found = true;
                    break 'surfaces;
                }
            }
        }
        assert!(found, "no direct drag move for cube {index}");
        println!("cube {index}: {expect} colors, {} parts", parts.len());
    }
}

#[test]
fn pcubes_classics_render_offscreen() {
    let cam = Camera::default();
    let origin = egui::pos2(160., 160.);
    for index in 4..=12 {
        let board = Board::load(index);
        let palette: Vec<_> = board
            .palette()
            .unwrap()
            .into_iter()
            .map(|[r, g, b]| egui::Color32::from_rgb(r, g, b))
            .collect();
        let scene = Scene::new(&board.observe(), cam, origin, 90., None, &palette);
        let image = tiny_skia::Pixmap::decode_png(&scene.png(320).unwrap()).unwrap();
        let visible = (0..320)
            .flat_map(|y| (0..320).map(move |x| (x, y)))
            .filter(|&(x, y)| image.pixel(x, y).is_some_and(|p| p.alpha() > 0))
            .count();
        assert!(
            visible > 1000,
            "cube {index} rendered only {visible} pixels"
        );
    }
}

#[test]
fn large_source_model_fits_like_classic_cube() {
    let specs = cubes();
    let index = specs
        .iter()
        .position(|spec| spec.name == "248 Cube")
        .unwrap();
    let board = Board::load(index);
    let parts = board.observe();
    let base = 100.;
    let classic_unit = scene::fit_unit(&Board::load(0).observe(), base);
    let unit = scene::fit_unit(&parts, base);
    assert!((classic_unit - base).abs() < 1e-4);
    assert!((unit - base * 3.0 / 8.0).abs() < 1e-2);

    let palette: Vec<_> = board
        .palette()
        .unwrap()
        .into_iter()
        .map(|[r, g, b]| egui::Color32::from_rgb(r, g, b))
        .collect();
    let size = 256;
    let scene = Scene::new(
        &parts,
        Camera::default(),
        egui::pos2(size as f32 / 2., size as f32 / 2.),
        scene::fit_unit(&parts, size as f32 * 0.72 / 5.94),
        None,
        &palette,
    );
    let image = scene.raster(size).unwrap();
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (size, 0, size, 0);
    for (i, pixel) in image.pixels().iter().enumerate() {
        if pixel.alpha() > 0 {
            let x = (i as u32) % size;
            let y = (i as u32) / size;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    assert!(min_x > 20 && min_y > 20, "{min_x},{min_y}");
    assert!(max_x < size - 20 && max_y < size - 20, "{max_x},{max_y}");
}

#[test]
fn jumbling_drag_advances_to_the_next_stop() {
    let board = Board::load(11);
    let path = board.plan("A0L0~'").unwrap();
    assert!((path.angle.to_degrees() - 70.52877936550931).abs() < 1e-6);
    let moved = board.attempt(&"A0L0~'".into()).unwrap();
    let back = moved.attempt(&"A0L0~".into()).unwrap();
    assert!(back.is_solved());
}

#[test]
fn bagua_blocks_whole_puzzle_after_three_turns() {
    let mut app = Cubex::default();
    app.select_cube(3);
    for name in ["A0L2", "A2L2", "A1L2"] {
        play(&mut app, name);
        assert_eq!(
            app.session.events().last().unwrap().outcome,
            Outcome::Applied
        );
    }
    play(&mut app, "A0L0");
    assert!(matches!(app.blocked, Some((_, Block::WholePuzzle))));
    for name in ["A1L2'", "A2L2'", "A0L2'"] {
        play(&mut app, name);
    }
    assert!(app.session.is_solved());
}

#[test]
fn wide_turn_scramble_and_classic_edge_drag() {
    let index = board::catalog_entries()
        .iter()
        .position(|entry| entry.source.ends_with("Chimera Super Giant 2x2+10x10.xml"))
        .unwrap();
    let puzzle = Board::load(board::BUILTIN_CUBES + index);
    assert!(puzzle.scramble_axis("3Rw").is_some());
    let (_, moves) = scramble_path(puzzle, 6, &mut fastrand::Rng::with_seed(42));
    assert_eq!(moves.len(), 6);
    let cube = Board::load(0);
    for x in [-1.5, 1.5] {
        let name = cube.drag_name(0, V::X * x, true, false).unwrap();
        assert!(cube.plan(&name).is_ok());
    }
}

#[test]
#[ignore = "manual timing of UI work at simulated 60 Hz"]
fn large_scramble_timing() {
    let index = board::catalog_entries()
        .iter()
        .position(|e| e.source.ends_with("Chimera Super Giant 2x2+10x10.xml"))
        .unwrap();
    let mut app = Cubex::default();
    app.select_cube(board::BUILTIN_CUBES + index);
    fastrand::seed(42);
    let clock = std::time::Instant::now();
    app.scramble();
    let click = clock.elapsed();
    let mut worst = std::time::Duration::ZERO;
    let mut cost = std::time::Duration::ZERO;
    let mut frame = 0;
    while app.phase == Phase::Scrambling {
        let start = std::time::Instant::now();
        app.tick(frame as f64 / 60.);
        let elapsed = start.elapsed();
        worst = worst.max(elapsed);
        cost += elapsed;
        frame += 1;
        std::thread::sleep(std::time::Duration::from_millis(16));
        assert!(frame < 1800);
    }
    eprintln!(
        "turns {} click {click:?} worst {worst:?} total tick {cost:?} frames {frame}",
        app.scramble_moves.len()
    );
    assert!(!app.session.is_solved());
}

#[test]
fn mcp_turns_preview_then_land_without_echoing_to_server() {
    let mut app = Cubex::default();
    for (name, solved) in [("R", false), ("R'", true)] {
        let target = app.session.puzzle().attempt(&name.to_owned()).unwrap();
        app.animate_mcp_turn(Some(name), target, 0.);
        let duration = app.animation.as_ref().unwrap().duration;
        app.tick(duration / 2.);
        let angle = app.preview.as_ref().unwrap().1.to_degrees();
        assert!((angle.abs() - 45.).abs() < 1e-6);
        assert_ne!(app.session.is_solved(), solved);
        app.tick(duration);
        assert_eq!(app.session.is_solved(), solved);
        assert!(app.preview.is_none() && app.mcp_target.is_none());
        assert!(!app.mcp_dirty);
    }
}

#[test]
fn butterfly_drag_tracks_both_arcs_and_lands_on_the_swapped_stickers() {
    let mut app = Cubex::default();
    let entry = board::twistylab_entries()
        .iter()
        .find(|e| e.name == "Butterfly")
        .unwrap();
    let t =
        cubex_twistylab::Twistylab::load_with_geometry(&entry.code, Some(&entry.geometry)).unwrap();
    app.session = Session::new(Board::Twistylab(t.clone()));
    assert_eq!(t.moves.len(), 12);
    for name in &t.moves {
        let path = app.session.puzzle().plan(name).unwrap();
        let rotation = DQuat::from_axis_angle(path.axis, path.angle);
        let after = t.attempt(name).unwrap().stickers();
        let before = t.stickers();
        for &i in &path.moving {
            let end = rotation * t.centers[i];
            let j = path
                .moving
                .iter()
                .copied()
                .find(|&j| end.distance(t.centers[j]) < 1e-4)
                .unwrap();
            assert_ne!(i, j);
            assert_eq!(
                before[t.sticker_of_facelet[i]],
                after[t.sticker_of_facelet[j]]
            );
        }
        let part = path.moving[0];
        let hit = Hit {
            part,
            sub: 0,
            normal: t.face_normals[part],
            point: t.centers[part],
        };
        app.drag = Some(Drag {
            start: Pos2::ZERO,
            hit: Some(hit),
            locked: None,
        });
        let tangent = app.cam.vector(path.axis.cross(hit.point)).normalized();
        for sign in [1., -1.] {
            app.drag_turn(hit, tangent * sign * 50., 80., false);
            let (preview, angle) = app.preview.as_ref().unwrap();
            assert_eq!(&preview.name, name);
            assert!((angle.to_degrees() - f64::from(sign) * 90.).abs() < 1e-4);
        }
        app.preview = None;
    }
}

#[test]
fn butterfly_preview_shows_dark_interior_instead_of_background() {
    let entry = board::twistylab_entries()
        .iter()
        .find(|e| e.name == "Butterfly")
        .unwrap();
    let board = Board::Twistylab(
        cubex_twistylab::Twistylab::load_with_geometry(&entry.code, Some(&entry.geometry)).unwrap(),
    );
    let palette = board
        .palette()
        .unwrap()
        .into_iter()
        .map(|[r, g, b]| egui::Color32::from_rgb(r, g, b))
        .collect::<Vec<_>>();
    let path = board.plan("UF2").unwrap();
    let preview = (path, std::f64::consts::FRAC_PI_2);
    let cam = Camera::default();
    let origin = egui::pos2(128., 128.);
    let unit = 256. * 0.72 / 5.94;
    let mut flat = board.observe();
    for surface in &mut flat {
        surface.double_sided = false;
    }
    let solid = board.observe();
    let hollow = Scene::new(&flat, cam, origin, unit, Some(&preview), &palette)
        .raster(256)
        .unwrap();
    let filled = Scene::new(&solid, cam, origin, unit, Some(&preview), &palette)
        .raster(256)
        .unwrap();
    let mut covered = 0;
    for (a, b) in hollow.pixels().iter().zip(filled.pixels().iter()) {
        if a.alpha() == 0 && b.alpha() == 255 {
            assert!(b.red() < 110 && b.green() < 110 && b.blue() < 130);
            covered += 1;
        }
    }
    assert!(
        covered > 30,
        "expected opened cut to be filled, got {covered}"
    );
}
