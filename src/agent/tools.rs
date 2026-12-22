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
    /// Research workspace or Lua tool; available only in research mode.
    Research,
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

fn path_schema() -> Value {
    object(
        json!({"path": {"type": "string", "description": "Workspace-relative path, for example puzzle/current.json"}}),
        &["path"],
    )
}

fn read_schema() -> Value {
    object(
        json!({
            "path": {"type": "string", "description": "Workspace-relative file path"},
            "offset": {"type": "integer", "minimum": 0, "default": 0, "description": "Byte offset"},
            "limit": {"type": "integer", "minimum": 1, "default": 65536, "description": "Maximum bytes returned"}
        }),
        &["path"],
    )
}

fn slice_schema() -> Value {
    object(
        json!({
            "path": {"type": "string"},
            "limit": {"type": "integer", "minimum": 1, "default": 4096}
        }),
        &["path"],
    )
}

fn write_schema() -> Value {
    object(
        json!({
            "path": {"type": "string", "description": "Workspace-relative path outside puzzle/"},
            "content": {"type": "string"},
            "append": {"type": "boolean", "default": false}
        }),
        &["path", "content"],
    )
}

fn edit_schema() -> Value {
    object(
        json!({
            "path": {"type": "string"},
            "old": {"type": "string", "minLength": 1},
            "new": {"type": "string"},
            "replace_all": {"type": "boolean", "default": false, "description": "Default requires a unique match"}
        }),
        &["path", "old", "new"],
    )
}

fn grep_schema() -> Value {
    object(
        json!({
            "pattern": {"type": "string", "description": "Literal substring"},
            "path": {"type": "string", "default": "."},
            "max_results": {"type": "integer", "minimum": 1, "default": 50}
        }),
        &["pattern"],
    )
}

fn json_read_schema() -> Value {
    object(
        json!({
            "path": {"type": "string"},
            "pointer": {"type": "string", "default": "", "description": "RFC 6901 JSON Pointer, empty for the whole document"}
        }),
        &["path"],
    )
}

fn json_browse_schema() -> Value {
    object(
        json!({
            "path": {"type": "string"},
            "pointer": {"type": "string", "default": "", "description": "RFC 6901 JSON Pointer, empty for the document root"},
            "offset": {"type": "integer", "minimum": 0, "default": 0},
            "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 40}
        }),
        &["path"],
    )
}

fn lua_schema() -> Value {
    object(
        json!({
            "file": {"type": "string", "description": "Workspace-relative Lua script path"},
            "args": {"type": "array", "items": {"type": "string"}, "description": "Optional arguments available as global arg[1..]"}
        }),
        &["file"],
    )
}

fn lua_eval_schema() -> Value {
    object(json!({"code": {"type": "string"}}), &["code"])
}

fn ls_schema() -> Value {
    object(json!({"path": {"type": "string", "default": "."}}), &[])
}

static RESEARCH_TOOLS: [ToolSpec; 12] = [
    ToolSpec {
        name: "ls",
        signature: "ls(path=\".\")",
        description: "列工作区目录，返回名称、类型和大小。puzzle/ 为只读目录。",
        kind: ToolKind::Research,
        schema: ls_schema,
    },
    ToolSpec {
        name: "mkdir",
        signature: "mkdir(path)",
        description: "在工作区创建目录，不能写入 puzzle/。",
        kind: ToolKind::Research,
        schema: path_schema,
    },
    ToolSpec {
        name: "read",
        signature: "read(path,offset=0,limit=65536)",
        description: "分页读取 UTF-8 文本。返回 content、size、next、truncated，可按 next 续读。",
        kind: ToolKind::Research,
        schema: read_schema,
    },
    ToolSpec {
        name: "write",
        signature: "write(path,content,append=false)",
        description: "写入或追加 UTF-8 文本。有文件数、单文件与总空间上限。",
        kind: ToolKind::Research,
        schema: write_schema,
    },
    ToolSpec {
        name: "head",
        signature: "head(path,limit=4096)",
        description: "查看文件开头若干字节。",
        kind: ToolKind::Research,
        schema: slice_schema,
    },
    ToolSpec {
        name: "tail",
        signature: "tail(path,limit=4096)",
        description: "查看文件末尾若干字节。",
        kind: ToolKind::Research,
        schema: slice_schema,
    },
    ToolSpec {
        name: "grep",
        signature: "grep(pattern,path=\".\",max_results=50)",
        description: "在文本文件中查找字面子串，返回 path、line、column、text。",
        kind: ToolKind::Research,
        schema: grep_schema,
    },
    ToolSpec {
        name: "json_read",
        signature: "json_read(path,pointer=\"\")",
        description: "按 RFC 6901 JSON Pointer 读取 JSON 值；过大时只返回字节数与预览。",
        kind: ToolKind::Research,
        schema: json_read_schema,
    },
    ToolSpec {
        name: "json_browse",
        signature: "json_browse(path,pointer=\"\",offset=0,limit=40)",
        description: "浏览 JSON 指定层级的结构：返回类型、条目数、字节数及分页子项的 pointer、类型和摘要；先用它定位，再用 json_read 取值。",
        kind: ToolKind::Research,
        schema: json_browse_schema,
    },
    ToolSpec {
        name: "edit",
        signature: "edit(path,old,new,replace_all=false)",
        description: "局部替换文本。默认要求唯一命中，失败时原文件不变。",
        kind: ToolKind::Research,
        schema: edit_schema,
    },
    ToolSpec {
        name: "lua",
        signature: "lua(file,args)",
        description: "在受限 Lua 5.4 沙箱运行工作区脚本，返回受限 output、returns、耗时。大结果写工作区文件。",
        kind: ToolKind::Research,
        schema: lua_schema,
    },
    ToolSpec {
        name: "lua_eval",
        signature: "lua_eval(code)",
        description: "运行短 Lua 代码，同一沙箱和限制。",
        kind: ToolKind::Research,
        schema: lua_eval_schema,
    },
];

pub fn list_for(research: bool) -> Vec<&'static ToolSpec> {
    let mut tools: Vec<&'static ToolSpec> = TOOLS.iter().collect();
    if research {
        tools.extend(RESEARCH_TOOLS.iter());
    }
    tools
}

pub fn find_for(research: bool, name: &str) -> Option<&'static ToolSpec> {
    find(name).or_else(|| {
        research
            .then(|| RESEARCH_TOOLS.iter().find(|tool| tool.name == name))
            .flatten()
    })
}

pub fn is_research_tool(name: &str) -> bool {
    RESEARCH_TOOLS.iter().any(|tool| tool.name == name)
}

pub const PROMPT_HEADER: &str = r#"你在真实模拟器里玩魔方。目标是复原当前打乱局面，直接开始复原。按图片判断，模拟器验证成功后自动结束。
只输出一个 JSON 对象 {"memo":"给下一轮自己的简短提醒","actions":[...]}，memo 最多200字，推荐写成“已确认:...；假设:...；下一步:...；资料:...”。每轮1到8个动作，按顺序执行。出错、受阻或复原即中断序列。只看到最后一张图。最近一轮回执在 feedback，旧回执压缩在 earlier_feedback，可以主动读写笔记。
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

pub const RESEARCH_HEADER: &str = r#"你在真实模拟器里以研究模式玩魔方。目标是复原当前打乱局面。你可以读取机械定义和当前局面、编写 Lua 脚本做计算、在工作区保存中间数据并反复修改。按证据决定动作，真实转动仍通过 twist 工具，由模拟器判定是否成功。
只输出一个 JSON 对象 {"memo":"给下一轮自己的简短提醒","actions":[...]}，memo 最多200字，推荐写成“已确认:...；假设:...；下一步:...；资料:...”。每轮1到8个动作，按顺序执行。出错、受阻或复原即中断序列。研究工具的回执会进入下一轮的 feedback，更早的回执压缩保留在 earlier_feedback；脚本返回 solved=true 不会结束未复原的局面。
规则卡（常驻；只有细节不清时才 read("puzzle/schema.md")，不要每轮重读）：
- 文件：puzzle/definition.json（机械规则、命名动作、definition_id）、puzzle/expanded.json（顶层 parts 几何、/assembly/axes、/assembly/moves）、puzzle/solved.json（复原参考态）、puzzle/current.json（真实当前局面，带 revision）、puzzle/schema.md。
- 常见路径：current.json/solved.json 的贴纸在 /state/stickers；装配快照在 /state/snapshot；离散步在 /state/discrete；经典三阶面在 /state/faces；动作定义在 /assembly/actions，判据在 /assembly/solved。先用 json_browse 查看键和类型，再用 json_read 按 pointer 取值；不要用 head 猜大 JSON。
- 约定：坐标右手 [x,y,z]、四元数 [x,y,z,w]、索引除 region 外均 0 起；twist/hold 的 degrees 正值从轴正端看顺时针，与 region 无关，region 方向以 axes() 为准。
- Lua 模板：local c=json.decode(fs.read("puzzle/current.json"))；local s=json.decode(fs.read("puzzle/solved.json"))；计算后 fs.write("summary.json", json.encode(result)) 并 return result。大结果写工作区，回执保持小。
- 记忆：确认可复用事实或连续探索后写 note_create(scope="puzzle", ...)；同一文件未变时重复读取会返回 cached 摘要，直接复用 earlier_feedback 里对应轮次的正文。
工作区布局：puzzle/ 只读。其余路径可自由创建脚本、模块、数据和 tutorial.md。
资源限制：Lua 时间与内存、输出、回执、读写量和文件配额均有限制；错误回执含脚本相对路径和行号。可用 twist 执行真实转动，用 look/sheet 看图确认。
动作格式如下，括号里的参数写成同级 JSON 字段。例如 {"op":"read","path":"puzzle/schema.md"}。
"#;

/// Build the research-mode prompt: workspace tools plus the normal tools.
pub fn research_prompt(puzzle: &str) -> String {
    let mut text = String::from(RESEARCH_HEADER);
    for tool in list_for(true) {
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
