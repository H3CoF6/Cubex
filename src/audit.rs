//! Headless smoke checks using the same scene and move selection as the desktop.
use super::*;
use scene::Scene;
use std::sync::atomic::{AtomicUsize, Ordering};

const STEPS: usize = 6;

fn reverse(board: &Board, name: &str) -> Option<Board> {
    match name.strip_suffix('\'') {
        Some(base) => board.attempt(&base.to_owned()),
        None => board.attempt(&format!("{name}'")),
    }
}

fn interaction(board: &Board) -> Result<(), &'static str> {
    let colors = board.palette().map(|p| {
        p.into_iter()
            .map(|[r, g, b]| egui::Color32::from_rgb(r, g, b))
            .collect::<Vec<_>>()
    });
    let palette = colors.as_deref().unwrap_or(&scene::PALETTE);
    let cam = Camera::default();
    let unit = 256. * 0.72 / 5.94
        * match board {
            Board::Classic(_) => 1.,
            Board::Puppet(_) => 0.64,
            _ => 3.,
        };
    let surfaces = board.observe();
    if surfaces
        .iter()
        .flat_map(|surface| &surface.solid.0)
        .filter_map(|face| face.sticker)
        .any(|id| id >= palette.len())
    {
        return Err("missing_sticker_color");
    }
    let scene = Scene::new(&surfaces, cam, egui::pos2(128., 128.), unit, None, palette);
    let pixels = scene.raster(256).map_err(|_| "render")?;
    if !pixels.pixels().iter().any(|p| p.alpha() > 0) {
        return Err("empty_frame");
    }
    let mut picked = false;
    let mut tried = std::collections::HashSet::new();
    for y in (4..256).step_by(8) {
        for x in (4..256).step_by(8) {
            let Some(hit) = scene.pick(egui::pos2(x as f32, y as f32)) else {
                continue;
            };
            picked = true;
            for delta in [Vec2::X, Vec2::Y, Vec2::splat(1.), egui::vec2(1., -1.)] {
                let Some(lock) = DragAxis::pick(board, hit, cam, delta * 60., false) else {
                    continue;
                };
                for positive in [lock.tangent.dot(delta) > 0., lock.tangent.dot(delta) < 0.] {
                    let Some(name) = lock.name(board, hit, positive, false) else {
                        continue;
                    };
                    if !tried.insert((hit.part, name.clone())) {
                        continue;
                    }
                    let Ok(path) = board.plan(&name) else {
                        continue;
                    };
                    if !path.moving.contains(&hit.part) {
                        return Err("wrong_part");
                    }
                    let moved = board.attempt(&name).ok_or("drag_commit")?;
                    let back = reverse(&moved, &name).ok_or("drag_inverse")?;
                    return if is_home(&back) == Some(true) && back.is_solved() == board.is_solved()
                    {
                        Ok(())
                    } else {
                        Err("drag_return")
                    };
                }
            }
        }
    }
    Err(if picked {
        "no_sampled_drag"
    } else {
        "no_sampled_hit"
    })
}

fn inspect(index: usize) -> Vec<&'static str> {
    let board = Board::load(index);
    let mut issues = Vec::new();
    let solved = board.is_solved();
    if !solved {
        issues.push("initially_unsolved");
    }
    if let Err(reason) = interaction(&board) {
        issues.push(reason);
    }
    let (mut state, steps) = scramble_path(board, STEPS, &mut fastrand::Rng::with_seed(42));
    if steps.len() < STEPS {
        issues.push("short_scramble");
    }
    for name in steps.iter().rev() {
        let Some(back) = reverse(&state, name) else {
            issues.push("scramble_inverse");
            return issues;
        };
        state = back;
    }
    if is_home(&state) != Some(true) || state.is_solved() != solved {
        issues.push("scramble_return");
    }
    issues
}

pub fn run() -> i32 {
    let specs = cubes();
    let next = AtomicUsize::new(0);
    let mut rows = std::thread::scope(|scope| {
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut rows = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= specs.len() {
                            break;
                        }
                        let issues = std::panic::catch_unwind(|| inspect(index))
                            .unwrap_or_else(|_| vec!["panic"]);
                        rows.push((index, issues));
                    }
                    rows
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    rows.sort_by_key(|r| r.0);
    let mut flagged = 0;
    for (index, issues) in rows {
        let spec = &specs[index];
        let catalog = board::catalog_entries();
        let source = if index < board::BUILTIN_CUBES {
            spec.id.as_str()
        } else if let Some(entry) = catalog.get(index - board::BUILTIN_CUBES) {
            entry.source.as_str()
        } else {
            spec.id.as_str()
        };
        flagged += usize::from(!issues.is_empty());
        println!(
            "{}",
            serde_json::json!({"source":source,"name":spec.name,"issues":issues})
        );
    }
    eprintln!("{} checked, {flagged} flagged", specs.len());
    i32::from(flagged > 0)
}
