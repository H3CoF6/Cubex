//! Host-owned puzzle exports for the research workspace.
//!
//! Everything here is derived from the same loaded reference and live `Board`
//! that the simulator uses. No setup history or saved solutions are exported.
use crate::Board;
use crate::board::Pcubes;
use crate::observation::Table;
use cubex_core::Puzzle;
use cubex_core::assembly::{Assembly, Motion, Part, SolvedRule};
use cubex_core::cube::Turn;
use cubex_core::geometry::Solid;
use cubex_core::mechanism::Mechanism;
use cubex_twistylab::Twistylab;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT_VERSION: u32 = 1;

/// Source file for the embedded Puppet I share code.
const PUPPET_SHARE: &str = include_str!("../../crates/cubex-twistylab/tests/puppet.code");

const CLASSIC_COLORS: [&str; 6] = ["R", "O", "W", "Y", "G", "B"];

fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn vec3(v: glam::DVec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn quat(q: glam::DQuat) -> Value {
    json!([q.x, q.y, q.z, q.w])
}

/// Kind label shared by definition/state files.
pub fn kind_of(board: &Board) -> &'static str {
    match board {
        Board::Classic(_) => "classic",
        Board::Puppet(_) => "puppet",
        Board::Wall(_) | Board::Bagua(_) | Board::Pcubes(_) => "assembly",
        Board::Twistylab(_) => "discrete",
    }
}

fn public_degrees(radians: f64) -> f64 {
    (-radians.to_degrees() * 1e6).round() / 1e6
}

/// Physical right-handed motion plus the executable public twist values.
fn motion_json(motion: Motion) -> Value {
    match motion {
        Motion::Exact(radians) => json!({
            "type": "exact",
            "radians": radians,
            "degrees": radians.to_degrees(),
            "twist_degrees": public_degrees(radians),
        }),
        Motion::Steps(steps) => json!({
            "type": "steps",
            "value": steps,
            "twist_steps": -steps,
        }),
    }
}

fn solved_json(assembly: &Assembly) -> Value {
    let rule = assembly.solved_rule();
    let mut value = json!({"rule": assembly.solved_rule_name()});
    match rule {
        SolvedRule::PlaneCount(n) | SolvedRule::DirectionsOrPlaneCount(n) => {
            value["parameter"] = json!(n);
        }
        _ => (),
    }
    let saved = assembly.saved_patterns();
    if !saved.is_empty() {
        value["saved_patterns"] = Value::Array(
            saved
                .iter()
                .map(|pattern| {
                    Value::Array(
                        pattern
                            .iter()
                            .map(|&(center, normal, color)| {
                                json!({
                                    "center": vec3(center),
                                    "normal": vec3(normal),
                                    "color": color,
                                })
                            })
                            .collect(),
                    )
                })
                .collect(),
        );
    }
    value
}

fn solid_json(solid: &Solid) -> Value {
    json!({
        "general": solid.1,
        "faces": solid.0.iter().map(|face| json!({
            "vertices": face.vertices.iter().map(|&v| vec3(v)).collect::<Vec<_>>(),
            "normal": vec3(face.normal),
            "sticker": face.sticker,
            "hidden_edges": face.hidden_edges,
        })).collect::<Vec<_>>(),
    })
}

fn parts_json(parts: &[Part]) -> Value {
    json!(
        parts
            .iter()
            .map(|part| json!({
                "logical": part.logical.iter().map(solid_json).collect::<Vec<_>>(),
                "collision": part.collision.iter().map(solid_json).collect::<Vec<_>>(),
                "surface": part.surface.iter().map(solid_json).collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>()
    )
}

/// Mechanical rules of an assembly: named grips, layered axes and solved rule.
pub fn assembly_rules(reference: &Board, assembly: &Assembly) -> Value {
    let actions = crate::observation::public_actions(reference);
    let mut moves = Map::new();
    for (name, grip) in assembly.grips() {
        moves.insert(
            name.clone(),
            json!({
                "axis": vec3(grip.axis),
                "pivot": vec3(grip.pivot),
                "bands": grip.bands.iter().map(|&(lo, hi)| json!([lo, hi])).collect::<Vec<_>>(),
                "motion": motion_json(grip.motion),
                "action": actions.get(&name).cloned().unwrap_or(Value::Null),
            }),
        );
    }
    let axes = assembly.rules_axes().map(|axes| {
        Value::Array(
            axes.iter()
                .enumerate()
                .map(|(index, axis)| {
                    json!({
                        "index": index,
                        "normal": vec3(axis.normal),
                        "pivot": vec3(axis.pivot),
                        "distances": axis.distances,
                        "stops": axis.stops,
                        "connected": axis.connected,
                        "follow_layer": axis.follow_layer,
                        "follow_part": axis.follow_part,
                        "limits": axis.limits,
                    })
                })
                .collect(),
        )
    });
    let mut selections = Map::new();
    if let Some(rules) = assembly.rules_moves() {
        for (name, selection) in rules {
            selections.insert(
                name.clone(),
                json!({
                    "axis": selection.axis,
                    "layers": selection.layers,
                    "motion": motion_json(selection.motion),
                    "action": actions.get(name).cloned().unwrap_or(Value::Null),
                }),
            );
        }
    }
    let mut strict = Map::new();
    if let Some(rules) = assembly.strict_moves() {
        for (name, turn) in rules {
            strict.insert(
                name.clone(),
                json!({
                    "axis": vec3(turn.axis),
                    "pivot": vec3(turn.pivot),
                    "min": turn.min,
                    "max": turn.max,
                    "angle": turn.angle,
                    "degrees": turn.angle.to_degrees(),
                    "twist_degrees": public_degrees(turn.angle),
                    "action": actions.get(name).cloned().unwrap_or(Value::Null),
                }),
            );
        }
    }
    let (phases, winding) = assembly.phases_winding();
    let solved = solved_json(assembly);
    let mut result = json!({
        "part_count": assembly.part_count(),
        "solved_rule": assembly.solved_rule_name(),
        "solved": solved,
        "moves": moves,
        "selections": selections,
        "strict_moves": strict,
        "actions": actions,
        "phases": phases,
        "winding": winding,
        "home_frame": {"rotation": [0.0, 0.0, 0.0, 1.0], "offset": [0.0, 0.0, 0.0]},
    });
    if let Some(parameter) = solved.get("parameter") {
        result["solved_rule_parameter"] = parameter.clone();
    }
    if let Some(patterns) = solved.get("saved_patterns") {
        result["saved_patterns"] = patterns.clone();
    }
    if let Some(axes) = axes {
        result["axes"] = axes;
    }
    result
}

/// Discrete rules of a mechanism: goal, bundles, named turns and clash tracks.
pub fn discrete_rules(mechanism: &Mechanism) -> Value {
    let def = mechanism.definition_rules();
    let mut turns = Map::new();
    for (name, rule) in &def.turns {
        let layer: Map<String, Value> = rule
            .layer
            .iter()
            .map(|(from, to)| (from.to_string(), json!(to)))
            .collect();
        let mut entry = json!({"layer": layer});
        if let Some(track) = &rule.track {
            entry["track"] = json!({"ring": track.ring, "steps": track.steps});
        }
        turns.insert(name.clone(), entry);
    }
    json!({
        "solved_rule": "stickers_equal_goal",
        "slot_count": def.goal.len(),
        "goal": def.goal,
        "bandage_groups": def.bandages,
        "turns": turns,
        "rings": def.rings,
        "fills": def.fills.iter().map(|fill| json!({
            "matches": fill.matches.iter().map(|(slot, color)| json!({"slot": slot, "color": color})).collect::<Vec<_>>(),
            "cells": fill.cells,
        })).collect::<Vec<_>>(),
    })
}

fn assembly_of(board: &Board) -> Option<&Assembly> {
    match board {
        Board::Puppet(a) | Board::Wall(a) | Board::Bagua(a) => Some(a),
        Board::Pcubes(Pcubes { assembly, .. }) => Some(assembly),
        _ => None,
    }
}

fn assemble_definition(puzzle: &str, reference: &Board) -> Result<Value, String> {
    let kind = kind_of(reference);
    let mut object = Map::new();
    object.insert("format".into(), json!(FORMAT_VERSION));
    object.insert("puzzle".into(), json!(puzzle));
    object.insert("kind".into(), json!(kind));
    match reference {
        Board::Classic(_) => {
            object.insert(
                "axes".into(),
                json!({
                    "A": [1.0, 0.0, 0.0],
                    "B": [0.0, 1.0, 0.0],
                    "C": [0.0, 0.0, 1.0],
                }),
            );
            object.insert("regions".into(), json!({
                "note": "region 1 is the positive outer layer, 2 the middle, 3 the negative outer layer",
                "count": 3,
            }));
            let mut moves = Map::new();
            for name in reference.grips().keys() {
                let turn = Turn::parse(name).ok_or_else(|| format!("bad classic move {name}"))?;
                let axis = ["A", "B", "C"][turn.axis];
                // region 1 is the positive outer layer, 2 middle, 3 negative outer.
                let region = (2 - turn.layer) as i64;
                // Public twist degrees are clockwise seen from the positive axis end.
                let degrees = -turn.angle().to_degrees();
                moves.insert(
                    name.clone(),
                    json!({
                        "axis": axis,
                        "region": region,
                        "degrees": degrees,
                        "quarters": turn.quarters,
                    }),
                );
            }
            object.insert("moves".into(), Value::Object(moves));
            object.insert("solved_rule".into(), json!("each_face_uniform_color"));
            object.insert("colors".into(), json!(CLASSIC_COLORS));
            object.insert(
                "faces".into(),
                json!({
                    "order": ["U", "F", "R", "D", "B", "L"],
                    "normals": {
                        "U": [0.0, 1.0, 0.0], "F": [0.0, 0.0, 1.0], "R": [1.0, 0.0, 0.0],
                        "D": [0.0, -1.0, 0.0], "B": [0.0, 0.0, -1.0], "L": [-1.0, 0.0, 0.0]
                    },
                    "cells": "3x3 per face, row 0 is top as seen from outside, col 0 is left"
                }),
            );
        }
        Board::Puppet(_) => {
            let assembly = assembly_of(reference).unwrap();
            let mechanism = cubex_twistylab::import_solved(PUPPET_SHARE)
                .map_err(|e| format!("puppet share: {e}"))?;
            object.insert("assembly".into(), assembly_rules(reference, assembly));
            object.insert("discrete".into(), discrete_rules(&mechanism));
            object.insert(
                "note".into(),
                json!("desktop uses the assembly; the discrete model comes from the same share code. Solved reference is the home pose, not the share's saved snapshot."),
            );
        }
        Board::Wall(assembly) => {
            let source: Value = serde_json::from_str(include_str!("../../assets/wallcube.json"))
                .map_err(|e| e.to_string())?;
            object.insert("source_definition".into(), source);
            object.insert("assembly".into(), assembly_rules(reference, assembly));
        }
        Board::Bagua(assembly) => {
            let source: Value = serde_json::from_str(include_str!("../../assets/bagua.json"))
                .map_err(|e| e.to_string())?;
            object.insert("source_definition".into(), source);
            object.insert("assembly".into(), assembly_rules(reference, assembly));
        }
        Board::Pcubes(pcubes) => {
            let source: Value = serde_json::from_str(&pcubes.definition)
                .map_err(|e| format!("pCubes source definition: {e}"))?;
            object.insert("source_definition".into(), source);
            object.insert(
                "assembly".into(),
                assembly_rules(reference, &pcubes.assembly),
            );
        }
        Board::Twistylab(t) => {
            object.insert("discrete".into(), discrete_rules(t.mechanism()));
            object.insert(
                "note".into(),
                json!("discrete slot model: moves permute sticker slots. Slots use 0-based indices into the goal array."),
            );
        }
    }
    Ok(Value::Object(object))
}

pub fn build_expanded(puzzle: &str, reference: &Board) -> Result<Value, String> {
    let kind = kind_of(reference);
    let mut object = Map::new();
    object.insert("format".into(), json!(FORMAT_VERSION));
    object.insert("puzzle".into(), json!(puzzle));
    object.insert("kind".into(), json!(kind));
    match reference {
        Board::Classic(_) => {
            object.insert(
                "axes".into(),
                json!({
                    "A": [1.0, 0.0, 0.0], "B": [0.0, 1.0, 0.0], "C": [0.0, 0.0, 1.0]
                }),
            );
            object.insert("regions".into(), json!({
                "A": {"1": "positive outer layer x=+1", "2": "middle layer x=0", "3": "negative outer layer x=-1"},
                "B": {"1": "positive outer layer y=+1", "2": "middle layer y=0", "3": "negative outer layer y=-1"},
                "C": {"1": "positive outer layer z=+1", "2": "middle layer z=0", "3": "negative outer layer z=-1"}
            }));
            object.insert(
                "sheet_faces".into(),
                json!({
                    "rows": [["B+", "C+", "A+"], ["B-", "C-", "A-"]],
                    "order": ["U", "F", "R", "D", "B", "L"],
                    "edges_order": ["top", "right", "bottom", "left"],
                }),
            );
            let table = Table::from_boards(reference.clone(), reference.clone(), 256)?;
            let sheet = table.sheet_data(false, true)?;
            object.insert("solved_faces".into(), json!(sheet.receipt["faces"]));
            object.insert("solved_edges".into(), json!(sheet.receipt["edges"]));
            object.insert("colors".into(), json!({
                "R": "red", "O": "orange", "W": "white", "Y": "yellow", "G": "green", "B": "blue"
            }));
        }
        Board::Puppet(_) | Board::Wall(_) | Board::Bagua(_) | Board::Pcubes(_) => {
            let assembly = assembly_of(reference).unwrap();
            object.insert("assembly".into(), assembly_rules(reference, assembly));
            object.insert("parts".into(), parts_json(assembly.parts_data()));
            object.insert(
                "geometry_note".into(),
                json!("assembly.parts.*.logical and collision are rule geometry; surface holds rendered sticker faces. Display geometry is not collision data."),
            );
            if let Board::Puppet(_) = reference {
                let info = cubex_twistylab::puppet_info(PUPPET_SHARE)
                    .map_err(|e| format!("puppet share: {e}"))?;
                let mechanism = cubex_twistylab::import_solved(PUPPET_SHARE)
                    .map_err(|e| format!("puppet share: {e}"))?;
                object.insert("discrete".into(), discrete_rules(&mechanism));
                object.insert(
                    "discrete_mapping".into(),
                    json!({
                        "part_faces": info.part_faces,
                        "slot_keys": info.slot_keys.iter().map(|(pos, normal)| {
                            json!({"position": pos, "normal": normal})
                        }).collect::<Vec<_>>(),
                        "note": "part_faces[part][face_index] is the discrete sticker id of that surface face. current.json derives discrete slot stickers and bundles from these poses.",
                    }),
                );
            }
        }
        Board::Twistylab(t) => {
            object.insert("discrete".into(), discrete_rules(t.mechanism()));
            object.insert("palette".into(), json!(t.palette));
            object.insert("has_3d".into(), json!(t.has_3d));
            object.insert(
                "tiles".into(),
                json!(
                    t.tiles
                        .iter()
                        .map(|tile| tile.iter().map(|&v| vec3(v)).collect::<Vec<_>>())
                        .collect::<Vec<_>>()
                ),
            );
            object.insert(
                "face_normals".into(),
                json!(t.face_normals.iter().map(|&v| vec3(v)).collect::<Vec<_>>()),
            );
            object.insert("sticker_of_facelet".into(), json!(t.sticker_of_facelet));
            object.insert(
                "moves".into(),
                json!(
                    t.moves
                        .iter()
                        .map(|name| json!({
                            "name": name,
                            "moving": t.moving.get(name).cloned().unwrap_or_default(),
                            "axis": vec3(t.move_axis.get(name).copied().unwrap_or(t.normal)),
                            "pivot": vec3(t.pivots.get(name).copied().unwrap_or(glam::DVec3::ZERO)),
                            "angle": t.move_angle.get(name).copied(),
                        }))
                        .collect::<Vec<_>>()
                ),
            );
            object.insert(
                "geometry_note".into(),
                json!("tiles are display polygons; discrete turns/bundles/rings/fills are the actual rules."),
            );
        }
    }
    Ok(Value::Object(object))
}

/// Current state payload. `solved` state uses the same shape with revision 0.
pub fn assemble_state(
    puzzle: &str,
    definition_id: &str,
    reference: &Board,
    board: &Board,
    revision: u64,
) -> Result<Value, String> {
    let mut object = Map::new();
    object.insert("format".into(), json!(FORMAT_VERSION));
    object.insert("puzzle".into(), json!(puzzle));
    object.insert("definition_id".into(), json!(definition_id));
    object.insert("revision".into(), json!(revision));
    object.insert("solved".into(), json!(board.is_solved()));
    let mut state = Map::new();
    match reference {
        Board::Classic(_) => {
            if !matches!(board, Board::Classic(_)) {
                return Err("board kind mismatch".into());
            }
            let table = Table::from_boards(reference.clone(), board.clone(), 256)?;
            let sheet = table.sheet_data(false, true)?;
            state.insert("faces".into(), json!(sheet.receipt["faces"]));
            state.insert("edges".into(), json!(sheet.receipt["edges"]));
            state.insert("rows".into(), json!(sheet.receipt["rows"]));
            state.insert("legend".into(), json!(sheet.receipt["legend"]));
            state.insert("colors".into(), json!(CLASSIC_COLORS));
        }
        Board::Twistylab(_) => {
            let Board::Twistylab(current) = board else {
                return Err("board kind mismatch".into());
            };
            populate_discrete(&mut state, current);
        }
        _ => {
            let Some(assembly) = assembly_of(board) else {
                return Err("board kind mismatch".into());
            };
            state.insert(
                "snapshot".into(),
                serde_json::to_value(assembly.snapshot(definition_id))
                    .map_err(|e| e.to_string())?,
            );
            state.insert("stickers".into(), assembly_stickers(board, assembly));
            state.insert(
                "frame".into(),
                json!({"rotation": quat(assembly.frame_pose().0), "offset": vec3(assembly.frame_pose().1)}),
            );
            if let Board::Puppet(_) = reference {
                state.insert(
                    "discrete".into(),
                    puppet_discrete_from_pose(reference, board)?,
                );
            }
        }
    }
    object.insert("state".into(), Value::Object(state));
    Ok(Value::Object(object))
}

fn populate_discrete(state: &mut Map<String, Value>, t: &Twistylab) {
    let mechanism = t.mechanism();
    let stickers = mechanism.slot_stickers();
    let goal = mechanism.goal();
    state.insert("goal".into(), json!(goal));
    state.insert(
        "stickers".into(),
        json!(
            stickers
                .iter()
                .enumerate()
                .map(|(slot, color)| json!({
                    "slot": slot,
                    "color": color,
                    "color_index": t.color_index(color),
                }))
                .collect::<Vec<_>>()
        ),
    );
    state.insert("bundles".into(), json!(mechanism.groups()));
    state.insert(
        "colors".into(),
        json!(
            stickers
                .iter()
                .chain(goal.iter())
                .cloned()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        ),
    );
}

fn assembly_stickers(board: &Board, assembly: &Assembly) -> Value {
    let palette = board.palette();
    let mut stickers = Vec::new();
    for (part, sub, solid) in assembly.surfaces() {
        for (face_index, face) in solid.0.iter().enumerate() {
            let Some(color) = face.sticker else { continue };
            let center = face.vertices.iter().copied().sum::<glam::DVec3>()
                / face.vertices.len().max(1) as f64;
            let rgb = palette
                .as_ref()
                .and_then(|palette| palette.get(color).copied());
            stickers.push(json!({
                "part": part,
                "sub": sub,
                "face_index": face_index,
                "center": vec3(center),
                "normal": vec3(face.normal),
                "color": color,
                "rgb": rgb.map(|[r, g, b]| json!([r, g, b])),
            }));
        }
    }
    Value::Array(stickers)
}

/// Derive Puppet I discrete stickers and bundles from the live part poses and
/// the share slot mapping, without setup history or move replay.
fn puppet_discrete_from_pose(reference: &Board, board: &Board) -> Result<Value, String> {
    if !matches!(reference, Board::Puppet(_)) || !matches!(board, Board::Puppet(_)) {
        return Err("board kind mismatch".into());
    }
    let Board::Puppet(assembly) = board else {
        unreachable!();
    };
    let info =
        cubex_twistylab::puppet_info(PUPPET_SHARE).map_err(|e| format!("puppet share: {e}"))?;
    let poses = assembly.part_poses();
    let by_slot: BTreeMap<([i32; 3], [i32; 3]), usize> = info
        .slot_keys
        .iter()
        .enumerate()
        .map(|(id, key)| (*key, id))
        .collect();
    let current_slot = |part: usize, id: usize| -> Result<usize, String> {
        let Some(&(rotation, offset)) = poses.get(part) else {
            return Err(format!("puppet sticker {id} refers to missing part {part}"));
        };
        let (position, normal) = info.slot_keys[id];
        let position = rotation * glam::DVec3::from_array(position.map(f64::from)) + offset;
        let normal = rotation * glam::DVec3::from_array(normal.map(f64::from));
        let key = (
            position.round().as_ivec3().to_array(),
            normal.round().as_ivec3().to_array(),
        );
        by_slot
            .get(&key)
            .copied()
            .ok_or_else(|| format!("puppet sticker {id} maps outside the slot table"))
    };
    let count = info.goal.len();
    let mut stickers: Vec<Option<String>> = vec![None; count];
    let mut sticker_part = vec![usize::MAX; count];
    let place = |part: usize,
                 id: usize,
                 sticker_part: &mut Vec<usize>,
                 stickers: &mut Vec<Option<String>>|
     -> Result<(), String> {
        let slot = current_slot(part, id)?;
        if stickers[slot].is_some() {
            return Err("two puppet stickers occupy one slot".into());
        }
        sticker_part[id] = part;
        stickers[slot] = Some(info.goal[id].clone());
        Ok(())
    };
    for (part, faces) in info.part_faces.iter().enumerate() {
        for &id in faces.iter().flatten() {
            // One rigid sticker can cover several surface tiles; keep one slot.
            if id < count && sticker_part[id] == part {
                continue;
            }
            if id >= count || sticker_part[id] != usize::MAX {
                return Err("invalid puppet sticker mapping".into());
            }
            place(part, id, &mut sticker_part, &mut stickers)?;
        }
    }
    // Hidden stickers (empty-cell share pieces) live on the logical cubes of a
    // rigid part. Match their home slot position to those cube centers.
    let mut center_part: BTreeMap<[i32; 3], usize> = BTreeMap::new();
    for (part, data) in assembly.parts_data().iter().enumerate() {
        for solid in data.logical.iter().chain(&data.collision) {
            let mut lo = glam::DVec3::splat(f64::INFINITY);
            let mut hi = glam::DVec3::splat(f64::NEG_INFINITY);
            for face in &solid.0 {
                for &vertex in &face.vertices {
                    lo = lo.min(vertex);
                    hi = hi.max(vertex);
                }
            }
            if lo.is_finite() && hi.is_finite() {
                let center = ((lo + hi) * 0.5).round().as_ivec3().to_array();
                center_part.entry(center).or_insert(part);
            }
        }
    }
    for id in 0..count {
        if sticker_part[id] != usize::MAX {
            continue;
        }
        let position = info.slot_keys[id].0;
        let Some(&part) = center_part.get(&position) else {
            return Err(format!("puppet sticker {id} has no physical part"));
        };
        place(part, id, &mut sticker_part, &mut stickers)?;
    }
    let mut placed = Vec::with_capacity(count);
    for (slot, color) in stickers.into_iter().enumerate() {
        placed.push(color.ok_or_else(|| format!("puppet slot {slot} has no sticker"))?);
    }
    let mut bundles = Vec::with_capacity(info.bandage_groups.len());
    for group in &info.bandage_groups {
        let mut slots = Vec::with_capacity(group.len());
        for &id in group {
            if id >= count || sticker_part[id] == usize::MAX {
                return Err("puppet bandage refers to unknown sticker".into());
            }
            slots.push(current_slot(sticker_part[id], id)?);
        }
        bundles.push(slots);
    }
    let colors: Vec<String> = info
        .goal
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(json!({
        "goal": info.goal,
        "stickers": placed,
        "bundles": bundles,
        "colors": colors,
    }))
}

/// Build definition and expanded JSON plus a stable definition id. The id
/// covers both the mechanical rules/criteria and the expanded geometry.
pub fn build_definition(puzzle: &str, reference: &Board) -> Result<(Value, Value, String), String> {
    let mut definition = assemble_definition(puzzle, reference)?;
    let mut expanded = build_expanded(puzzle, reference)?;
    let canonical = serde_json::to_string(&json!({
        "definition": definition,
        "expanded": expanded,
    }))
    .map_err(|e| e.to_string())?;
    let id = format!("{:016x}", fnv64(canonical.as_bytes()));
    definition["definition_id"] = json!(id);
    expanded["definition_id"] = json!(id);
    Ok((definition, expanded, id))
}

/// Lua and field documentation shipped as `puzzle/schema.md`.
pub fn schema_markdown(puzzle: &str, kind: &str) -> String {
    format!(
        r#"# Cubex research workspace schema

Puzzle: `{puzzle}` · kind: `{kind}` · format version: {FORMAT_VERSION}

## Files

| Path | Access | Contents |
|---|---|---|
| `puzzle/definition.json` | read-only | mechanical rules, named moves, solved rule, `format`, `puzzle`, `definition_id` |
| `puzzle/expanded.json` | read-only | logical/collision/surface geometry, axes, stops, linked layers, or discrete turns/rings/fills |
| `puzzle/solved.json` | read-only | solved reference state, same shape as current, `revision` is 0 |
| `puzzle/current.json` | read-only | live state exported from the real board, `revision` increases on every applied twist |
| `puzzle/schema.md` | read-only | this file |

Definition, expanded and solved files stay stable for the whole game. Every
export carries `format`, `puzzle` and `definition_id`; the id hashes both the
mechanical rules/criteria and the expanded geometry. Compare `definition_id`
in `current.json` (and `solved.json` and `expanded.json`) with
`definition.json` to check that files belong together. `revision` changes only
after a twist that actually changed the board; camera, notes, file operations,
Lua execution and blocked twists do not change it. Reading the same version
inside one Lua execution always sees the same snapshot.

## Coordinates and conventions

- Length units are puzzle grid units. Axes use right-handed `[x, y, z]`.
- Quaternions are `[x, y, z, w]` and pose transforms map home point `p` to
  `rotation * p + offset`.
- Part, sticker, face, slot and layer indices are 0-based unless a documented
  field says otherwise (for example `region` is 1-based).
- Moves are names matching the simulator (`R`, `U`, `A0L1`, ...). Positive
  degrees are clockwise seen from the positive axis end, independent of the
  camera and region.
- Assemblies distinguish physical and public angles. `motion.radians` and
  `motion.degrees` (and `motion.value` for steps) are internal right-handed
  values. `motion.twist_degrees` / `motion.twist_steps` and the `action`
  object (`axis`, `region`, `degrees` or `steps`) are the public values that
  `twist` / `hold` accept. Executing `action` runs that grip. On layered
  puzzles with a moving frame (`state.frame.rotation` changes), move axes
  follow the frame; the `action` labels and values stay valid.
- `assembly.solved` gives the full criterion: `rule`, `parameter` for
  `plane_count` / `directions_or_plane_count`, and `saved_patterns` sticker
  lists (home `center`, `normal`, palette `color`). `source_definition` is
  the original construction definition when available.
- `stickers` entries carry `color` (palette index for assemblies, color name
  for discrete models) and `rgb` where available. `collision` geometry is the
  actual判定 data; `surface` is display geometry.
- Classic `state.faces` maps face name to three strings of three color letters
  (`R` red, `O` orange, `W` white, `Y` yellow, `G` green, `B` blue). Rows run
  top to bottom as seen from outside; columns run left to right. `state.edges`
  lists adjacent faces in top, right, bottom, left order.
- Discrete models use `state.stickers[slot].color`, `state.bundles` (groups of
  slot indices that move as one unit) and `definition.discrete.turns` with
  source -> destination slot maps and optional clash `track`.
- Puppet I exports both the assembly snapshot/stickers and `state.discrete`
  derived from the live part poses and the slot mapping, so it is valid even
  without host setup history.

## Browsing JSON

Use `json_browse(path, pointer="", offset=0, limit=40)` to inspect one level
of a JSON file without loading huge documents into context. It returns the
node type, byte size, child count and paginated entries with each child's RFC
6901 pointer and a compact summary; pass an entry pointer back to drill down,
then use `json_read` for exact scalar values or Lua for aggregation. `json_read`
on a large container only returns a preview.

For assembly exports such as Skewb: live stickers are under `/state/stickers`
in `current.json` and `solved.json`, geometry is under top-level `/parts` in
`expanded.json`, axes are under `/assembly/axes`, and named actions are under
`/assembly/actions` in `definition.json`. Confirm paths with `json_browse`
instead of guessing pointers.

## Lua API

Scripts run in Lua 5.4 with math, table, string, utf8, bitwise operators and
workspace modules. There is no `io`, `os`, `package`, `debug`, process,
network or arbitrary filesystem access.

```lua
local json = json
local solved = json.decode(fs.read("puzzle/solved.json"))
local current = json.decode(fs.read("puzzle/current.json"))
assert(current.definition_id == solved.definition_id)

-- JSON conventions: arrays decode to 1-based Lua tables using the array
-- metatable; objects use string keys; JSON null decodes to `json.null`
-- (base64 utf8 text); JSON numbers decode to Lua numbers. Encode an empty
-- array with `json.array()`. A plain empty table encodes as `{{}}`.
local next_move = "R'"
fs.write("result.json", json.encode({{"revision" = current.revision, "suggest" = next_move}}))
return {{"revision" = current.revision, "solved" = current.solved}}
```

Available globals:

- `json.encode(value) -> string`, `json.decode(text) -> value`,
  `json.null`, `json.array()`
- `fs.read(path) -> string`, `fs.write(path, text)`, `fs.append(path, text)`,
  `fs.exists(path) -> boolean`, `fs.list(path) -> table`, `fs.read_bytes(path) -> string`,
  `fs.write_bytes(path, bytes_text)`
- `print(...)` writes to the bounded script output. Standard Lua `require`
  loads `name.lua` or `name/init.lua` relative to the workspace root.

Limits: execution time, memory, output and return size are bounded. Large
results belong in workspace files. Errors include the script relative path and
line number.
"#,
        FORMAT_VERSION = FORMAT_VERSION
    )
}
