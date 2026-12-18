//! Single source of truth for every tool available to a player agent.
//!
//! The internal headless agent builds its prompt from this registry, and the
//! external MCP server derives `tools/list` and parameter schemas from it.
//! Adding a tool here (plus its execution arm) exposes it to both sides.
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    /// Camera or information tool; renders one PNG and does not change the cube.
    Observe,
    /// Single turn or MCP batch.
    Twist,
    /// Persistent note operation; returns JSON only.
    Note,
}

pub struct ToolSpec {
    pub name: &'static str,
    /// Compact signature shown in the internal agent prompt.
    pub signature: &'static str,
    pub description: &'static str,
    pub kind: ToolKind,
    schema: fn() -> Value,
}

impl ToolSpec {
    pub fn input_schema(&self) -> Value {
        (self.schema)()
    }

    pub fn mcp_description(&self) -> String {
        let mut description = format!("{} {}", self.signature, self.description);
        if self.name == "twist" {
            description.push_str("默认仅文本回执，image=true 附图。");
        }
        description
    }

    pub fn prompt_line(&self) -> String {
        format!("{} {}", self.signature, self.description)
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

fn no_args() -> Value {
    object(json!({}), &[])
}

fn face_schema() -> Value {
    object(
        json!({
            "axis": {"type": "string", "description": "Axis label reported by axes(), such as A or B"},
            "side": {"type": "integer", "enum": [-1, 1]}
        }),
        &["axis", "side"],
    )
}

fn hold_schema() -> Value {
    object(
        json!({
            "axis": {"type": "string"},
            "region": {"type": "integer", "minimum": 1},
            "degrees": {"type": "number", "description": "Signed rotation angle; provide either degrees or steps"},
            "steps": {"type": "integer", "description": "Signed detent steps; ±1 is one minimum step"}
        }),
        &["axis", "region"],
    )
}

fn image_option() -> Value {
    json!({"type":"boolean","default":false,"description":"Include one final PNG"})
}
fn twist_schema() -> Value {
    let mut schema = hold_schema();
    schema["properties"]["image"] = image_option();
    schema
}
pub const MAX_MOVES: usize = 8;
fn sequence_schema() -> Value {
    object(
        json!({"moves":{"type":"array","minItems":1,"maxItems":MAX_MOVES,"items":hold_schema()},"image":image_option()}),
        &["moves"],
    )
}
fn sheet_schema() -> Value {
    object(
        json!({"mode":{"type":"string","enum":["both","text","image"],"default":"both"}}),
        &[],
    )
}

fn orbit_schema() -> Value {
    object(
        json!({
            "yaw": {"type": "number", "description": "Degrees; positive turns the view right"},
            "pitch": {"type": "number", "description": "Degrees; positive raises the view"}
        }),
        &["yaw", "pitch"],
    )
}

fn zoom_schema() -> Value {
    object(
        json!({
            "x": {"type": "number", "minimum": 0, "maximum": 1},
            "y": {"type": "number", "minimum": 0, "maximum": 1},
            "factor": {"type": "number", "minimum": 1, "maximum": 6}
        }),
        &["x", "y", "factor"],
    )
}

fn note_list_schema() -> Value {
    object(
        json!({
            "offset": {"type": "integer", "minimum": 0}
        }),
        &[],
    )
}

fn note_id_schema() -> Value {
    object(
        json!({
            "id": {"type": "integer"}
        }),
        &["id"],
    )
}

fn note_create_schema() -> Value {
    object(
        json!({
            "title": {"type": "string", "minLength": 1, "maxLength": 60},
            "summary": {"type": "string", "minLength": 1, "maxLength": 120},
            "content": {"type": "string", "minLength": 1, "maxLength": 2400},
            "scope": {"type": "string", "enum": ["game", "puzzle", "global"], "default": "puzzle"},
            "pinned": {"type": "boolean", "default": false}
        }),
        &["title", "summary", "content"],
    )
}

fn note_update_schema() -> Value {
    object(
        json!({
            "id": {"type": "integer"},
            "title": {"type": "string", "minLength": 1, "maxLength": 60},
            "summary": {"type": "string", "minLength": 1, "maxLength": 120},
            "content": {"type": "string", "minLength": 1, "maxLength": 2400},
            "pinned": {"type": "boolean"}
        }),
        &["id"],
    )
}

static TOOLS: [ToolSpec; 17] = [
    ToolSpec {
        name: "twist",
        signature: "twist(axis,region,degrees)",
        description: "转指定区域。符号始终相对轴正端，与 region 无关。正值从正端看顺时针，从负端看逆时针。也可用 steps 替换 degrees，±1 是一个卡位或最小固定步长。",
        kind: ToolKind::Twist,
        schema: twist_schema,
    },
    ToolSpec {
        name: "sequence",
        signature: "sequence(moves,image=false)",
        description: "依次执行 1–8 个 {axis,region,degrees 或 steps}，符号同 twist。受阻、出错或复原即停，保留成功步骤，failed_at 从 1 开始。image=true 附最后一张图。",
        kind: ToolKind::Twist,
        schema: sequence_schema,
    },
    ToolSpec {
        name: "axes",
        signature: "axes()",
        description: "符号始终相对轴正端，与 region 无关。正值从正端看顺时针。看轴端标记、正转箭头和区域表，列出各轴区域与标称角度或卡位，包含可能受阻的握法。",
        kind: ToolKind::Observe,
        schema: no_args,
    },
    ToolSpec {
        name: "hold",
        signature: "hold(axis,region,degrees)",
        description: "符号始终相对轴正端，与 region 无关。负端看正值为逆时针。高亮指定握法，可用 steps 替换 degrees；图中箭头按当前视角显示。",
        kind: ToolKind::Observe,
        schema: hold_schema,
    },
    ToolSpec {
        name: "face",
        signature: "face(axis,side)",
        description: "正对指定轴端，side 为 1 或 -1。",
        kind: ToolKind::Observe,
        schema: face_schema,
    },
    ToolSpec {
        name: "sheet",
        signature: "sheet(mode)",
        description: "三阶六面，mode 可选 text（颜色矩阵）、image（标注图）、both（默认图文）。上排 U F R，下排 D B L。每格左上角为面名，四边标相邻面。",
        kind: ToolKind::Observe,
        schema: sheet_schema,
    },
    ToolSpec {
        name: "look",
        signature: "look()",
        description: "当前视角的正交投影，保留切缝和贴纸图案。",
        kind: ToolKind::Observe,
        schema: no_args,
    },
    ToolSpec {
        name: "reference",
        signature: "reference()",
        description: "同视角的模型初态，供对照，局面不变。",
        kind: ToolKind::Observe,
        schema: no_args,
    },
    ToolSpec {
        name: "opposite",
        signature: "opposite()",
        description: "水平绕到背面。",
        kind: ToolKind::Observe,
        schema: no_args,
    },
    ToolSpec {
        name: "orbit",
        signature: "orbit(yaw,pitch)",
        description: "相对当前视角转动，单位为度。yaw 正值向右观察，pitch 正值向上观察，重新居中。",
        kind: ToolKind::Observe,
        schema: orbit_schema,
    },
    ToolSpec {
        name: "zoom",
        signature: "zoom(x,y,factor)",
        description: "把当前图中归一化坐标 (x, y) 移到中心，左上角为 (0,0)，右下角为 (1,1)，缩放倍率 1 到 6。",
        kind: ToolKind::Observe,
        schema: zoom_schema,
    },
    ToolSpec {
        name: "reset_view",
        signature: "reset_view()",
        description: "恢复默认相机。",
        kind: ToolKind::Observe,
        schema: no_args,
    },
    ToolSpec {
        name: "note_create",
        signature: "note_create(title,summary,content,scope,pinned)",
        description: "写笔记。标题≤60字，摘要≤120字，写清何时值得翻阅，正文≤2400字。scope 可选 game 本局、puzzle 同种魔方跨局（默认）、global 全部。pinned 默认 false，最多置顶两篇常显正文。",
        kind: ToolKind::Note,
        schema: note_create_schema,
    },
    ToolSpec {
        name: "note_read",
        signature: "note_read(id)",
        description: "读全文。",
        kind: ToolKind::Note,
        schema: note_id_schema,
    },
    ToolSpec {
        name: "note_update",
        signature: "note_update(id,...)",
        description: "局部改标题、摘要、正文或置顶。",
        kind: ToolKind::Note,
        schema: note_update_schema,
    },
    ToolSpec {
        name: "note_delete",
        signature: "note_delete(id)",
        description: "删除笔记。",
        kind: ToolKind::Note,
        schema: note_id_schema,
    },
    ToolSpec {
        name: "note_list",
        signature: "note_list(offset)",
        description: "翻目录，每页16条，目录自动显示第一页。笔记是自己写的，可能有错。",
        kind: ToolKind::Note,
        schema: note_list_schema,
    },
];

pub fn list() -> &'static [ToolSpec] {
    &TOOLS
}

pub fn find(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|tool| tool.name == name)
}

pub const PROMPT_HEADER: &str = r#"你在真实模拟器里玩魔方。目标是复原当前打乱局面，直接开始复原。按图片判断，模拟器验证成功后自动结束。
只输出一个 JSON 对象 {"memo":"给下一轮自己的简短提醒","actions":[...]}，memo 最多200字。每轮1到8个动作，按顺序执行。出错、受阻或复原即中断序列。只看到最后一张图。每轮只保留近期动作回执和最后的提醒，可以主动读写笔记。
动作格式如下，括号里的参数写成同级 JSON 字段。例如 {"op":"face","axis":"B","side":1}。
"#;

pub const CLASSIC: &str = "标准三阶。轴 A 正端朝右，B 朝上，C 朝前。region 1 是正端外层，2 中层，3 负端外层。degrees 可选 ±90、±180。相机不影响编号。R U F 分别为 A1 B1 C1 的 +90°，L D B 分别为 A3 B3 C3 的 -90°。";

/// Build the internal player prompt directly from the shared tool registry.
pub fn prompt(puzzle: &str) -> String {
    let mut text = String::from(PROMPT_HEADER);
    for tool in list() {
        if tool.name == "sequence" {
            continue;
        }
        text.push_str(&tool.prompt_line());
        text.push('\n');
    }
    if puzzle == "3x3" {
        text.push_str(CLASSIC);
    } else {
        text.push_str(&format!("当前魔方 {puzzle}"));
    }
    text
}
