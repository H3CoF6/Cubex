# Cubex

Cubex 是一个用 Rust 2024 开发的异型魔方模拟器项目。目标是让人和 AI 在同一套规则下尝试复原，让观众看到一次试转如何变成猜想、实验、短公式和可复现的教程。

在项目根目录运行 `cargo run` 启动经典三阶。魔方由六次平面切割生成。运行 `cargo test --workspace` 检查几何、转动、回放、拾取和图片导出。

- 左侧菜单栏可收起为图标栏，包含魔方模拟、Agent 模式、多 Agent 竞速、深浅模式切换和设置。
- 拖动色块转层，短距离试转后松手会回弹。拖动空白处或按住右键拖动可改变视角，滚轮缩放。
- 按 R、L、U、D、F、B 转动外层，M、E、S 转动中层。按住 Shift 反向转动。记号跟随魔方的坐标轴，右上角的方向标随视角更新。
- 右侧面板提供打乱、复原和「查看步骤」。打乱按零件数动态决定步数（零件数的 3/4，至少 20 步）做随机转动，结束后开始计时和计步；复原回到复原态并清空步骤。打乱步骤和我的步骤显示在独立的小窗口中，点击「查看步骤」打开或关闭，控制面板下方留给魔方列表。
- 右侧面板底部是带搜索的魔方选择器，列出全部可加载的 pCubes 与 TwistyLab 魔方。设置页提供魔方元数据导入入口和多个 OpenAI 兼容的 AI 配置，配置保存在用户配置目录的 `cubex/ai.json`。每个 AI 配置可单独选择思考等级：默认、关闭、低、中、高或最高，分别对应请求中的 `thinking` 开关和 `reasoning_effort`；关闭后模型不再返回思考内容，对话面板也不显示思考区块。

切换魔方会重置局面、计时和步骤。前 13 个是内置精选魔方，之后 5768 个来自打包的 pCubes 目录 `assets/pcubes_catalog.json.gz`，支持按名称、菜单路径、作者和原文件名搜索。最后 45 个来自 `assets/twistylab.json`，是 TwistyLab 图库中 pCubes 没有的独立魔方（不含三阶图案和像素墙），其中傀儡 2 号、百亿桶等由 TwistyLab 分享码直接驱动。TwistyLab 图库魔方采用离散转动规则、捆绑和碰撞轨道，画面显示 TwistyLab 几何生成器给出的三维多边形模型；缺少 `c` 几何描述的条目使用按形状和模板生成的近似三维模型，资产仍保留分享自带的平面展开图作为后备。选择新模型时只加载对应的定义。目录模型复用桌面拖拽、打乱和复原逻辑，部分模型存在交互或复原判定异常。遇到机械阻挡时，左上角显示动作和原因。发生空间碰撞时，拖动会停在首次接触的位置，松手后回到沿途最近的合法停位。键盘转动也会在接触后回弹。步数只计实际完成的动作。异形魔方的拖动会按点击位置的局部运动方向选择转轴和所在层，不要求转轴沿世界坐标轴；使用 `turns` 的旧式定义按各层角度选择转动方向。

- Puppet I（傀儡 1 号）使用下文的离线分享样本，从复原态开始。R、U、F 转一层，L、D、B 对应宽转 r、u、f。按住 Shift 反向，按住空格再按键或拖动可做有方向的半转。例如按 D 做 u，此时 R 可以转，Shift + R 会被挡住。拖动时按抓住的整块选层，单层因捆绑无法带动它时会尝试宽转。从复原态依次按 D、Shift + B、空格 + R，可看到 `u f' R2` 的最后一步在约 148.63° 碰撞，回到 90° 并记作 `R`。
- 大雁八卦（DaYan Bagua）使用 Skallos 编写的 pCubes `Other cubes/OctoCube/Bagua.xml`，包含 146 个零件。按键或拖动每步转 45°，中层转动后方向标和选层跟随转轴。六个中心的卦纹由桌面端绘制，复原沿用原模型的颜色方向规则，不检查中心图案朝向。
- Wallcube 使用 pCubes 的 `Cubic/3x3xN cube/3x3x4 Wallcube.xml` 导出定义，设计者 Traiphum Prungtaengkit，原模型作者 xchemist。拖动可选中不同宽度的层，内核会自动联动跨层零件。Shift + L 执行 A0L0，L 执行 A0L0'。
- 斜转魔方（Skewb）、金字塔魔方（Pyraminx）、五魔方（Megaminx）、变形金字塔（Mastermorphix）、轴魔方（Axis Cube）、镜面魔方（Mirror Cube）和鬼魔方（Ghost Cube）使用对应的 pCubes 定义与调色板。五魔方有 12 色，镜面与鬼魔方为单色并按六个有向平面判定复原；鬼魔方的随层转轴会在转动后带着选层和方向标一起转。
- 曲线直升机（Curvy Copter）和直升机魔方（Helicopter Cube）支持摇移停位。普通拖动执行标准转动，按住空格拖动会走到下一个合法停位，例如曲线直升机 70.53° 的摇移角；打乱和逆向回放同样覆盖这些停位。

界面内嵌完整的思源黑体 CN Regular，使用 [SIL OFL 1.1](assets/OFL.txt) 许可。运行 `python3 tools/build_font.py` 可从本机原版 OTF 更新字库。

## Agent 自主复原与调试

研究模式的实施清单与验收用例见 [docs/agent-mlua/TODO.md](docs/agent-mlua/TODO.md) 和 [docs/agent-mlua/ACCEPTANCE.md](docs/agent-mlua/ACCEPTANCE.md)。下文先描述默认的视觉模式；研究模式由用户显式启用，见下一节。

在项目根目录运行 `cargo run -q --bin cubex-agent -- --length 3 --seed 42`。Agent 直接在进程内调用 Rust 的观察表，不启动 Python 或 `observe` 子进程。读取环境变量 `DEEPSEEK_API_KEY` 或在终端隐藏输入。模型是官方 DeepSeek Flash，默认开启思考（强度 high）；可用 `--reasoning off` 关闭思考，或用 `--reasoning low|medium|high|max` 调整思考强度。每次运行会产生 API 费用。三阶默认随机打乱三步，相邻步不同轴。指定种子可以重现初始局面，也能用 `--setup F U R2` 指定宿主动作。其他魔方需指定初始动作，例如 `--puzzle puppet --setup u`。

每轮只发送当前一张图、工具说明、最近八次操作、上轮提醒和笔记信息。模型返回含 `memo` 和 `actions` 的 JSON，每轮最多执行八次操作，遇到错误、卡住或复原立即停止该序列。视觉模式没有文件、网页、求解器或回放接口。桌面端和命令行默认不限制调用次数、动作数和输出 token，一直运行到复原、出错或手动停止，模型服务自身的限制仍然适用。命令行可用 `--tokens N` 限制整局输出，用 `--per-call N` 限制单次输出，均包括思考，输入另计。截断的回复不会执行。 客户端严格校验 UTF-8。若解码后的 memo 含替换字符 U+FFFD，保留上轮提醒，跳过整批动作并请求重试。

目录 `.local/agent` 可通过 `--home` 更换。不同实验组可以用不同目录隔离记忆。SQLite 笔记库 `notes.db` 按全局、魔方种类和单局隔离。模型可以使用 `note_create`、`note_update`、`note_read`、`note_delete` 和 `note_list`。标题与摘要由模型写，默认显示最近 16 篇目录，最多两篇可置顶显示正文。普通正文按需读取，读取结果在下一轮可见。

每局打印对应的 `runs/<局号>` 目录。日志含图片、提示词、笔记和模型响应，保留在本地。排查某轮时先看对应编号目录。

| 文件 | 记录内容 |
|---|---|
| host.json、result.json | 仅宿主可见的打乱与预算、最终判定和用量 |
| frames/ | 实际图片，编号按渲染顺序递增 |
| 001/request.json | 发送前保存的完整请求体，含系统提示词和 PNG 数据，不含认证头 |
| 001/input.json、001/view.json | 易读的用户输入和观察图片相对路径 |
| 001/response.json | 成功收到的 API 响应，含模型原文、停止原因和用量 |
| 001/events.json、001/timing.json | 实际执行的动作、回执、图片或错误，以及本轮耗时 |

运行 `cargo test --test agent` 离线验证循环、笔记读写、打乱种子、预算和请求格式。`examples/observe` 保留供无窗口逐行 JSON 观察调试。

### 研究模式

研究模式保留视觉模式，只由用户显式选择：命令行加 `--research`（`cargo run -q --bin cubex-agent -- --research`），桌面端在「Agent 模式」的新建实例弹窗勾选 “Research mode (workspace files + Lua, slower)”，默认不勾选。模式写入 `host.json` 的 `mode` 和桌面历史记录，重启或恢复历史时保留所属模式与运行目录；旧历史记录没有该字段时按视觉模式打开。

- 每局在 `runs/<局号>/workspace/` 拥有独立根目录（桌面的运行目录在用户配置目录 `cubex/agent/runs/` 下），跨轮持久化，实例之间互不可见。`puzzle/` 由宿主管理且只读，包含 `definition.json`、`expanded.json`、`solved.json`、`current.json` 和 `schema.md`；其余区域可自由创建脚本、目录、二进制数据和 `tutorial.md`。分享码只导出机械定义，不导出保存局面、历史或附带解法；导出文件不含打乱步骤、模型配置或凭据。
- 定义、展开数据和复原态每局生成一次；`current.json` 在真实转动成功时推进 `revision` 并原子重写，相机、笔记、文件操作、Lua 和完全受阻不推进。同一批动作中转完再读能看到新状态；写入失败时读取返回明确错误，恢复后重读可得到最新状态。
- 文件工具：`ls`、`mkdir`、`read`、`write`、`head`、`tail`、`grep`、`json_read`、`json_browse`、`edit`。文本按 UTF-8 处理，`read`/`head`/`tail` 返回截断标志和续读位置；`json_browse` 按 JSON Pointer 分页列出指定层级的类型、条目数、字节数和子项 pointer，适合先摸清大 JSON 结构再用 `json_read` 取精确值；`edit` 默认要求唯一命中，失败不改文件。工具和 Lua 共用访问控制：拒绝父目录、绝对路径、盘符、链接/目录联接和工作区外路径，`puzzle/` 只读。默认配额：单文件 4 MiB、512 个文件、总计 32 MiB、单次读取 64 KiB、Lua 读取单文件上限 16 MiB。
- Lua 5.4 由 `mlua` 内建编译（`lua54` + `vendored`，启用 `math`、`table`、`string`、`utf8`、`coroutine` 和位运算），无需另装 Lua。提供 `lua(file)` 运行工作区脚本、`lua_eval(code)` 运行短代码；全局 `fs` 读写工作区文件（文本/二进制），`json.decode`/`json.encode`/`json.null`/`json.array()` 处理 JSON，`require` 加载工作区 Lua 模块，修改模块后下次执行生效。禁用 `io`、`os`、`package`、`debug`、`dofile`、`loadfile` 和系统命令，不提供 Board、历史或求解器。默认限制：单次 5 秒、64 MiB 内存、输出 16 KiB、返回值 8 KiB；超时、内存超限、输出截断、取消、语法错误和运行错误都区分为回执字段，错误带脚本相对路径和可用行号，失败后仍可继续运行。结果通过文件持久化，回执有界，完整大结果需脚本写入工作区，模型不会自动收到原文件。
- 新工具不改变最近视图，不计入实际转动或受阻步数，脚本返回 `solved=true` 不会结束未复原局面。真实转动仍走 `twist`，由 Cubex 内核判定。
- 桌面运行中按停止会取消正在执行的 Lua（后台工作线程通过共享取消标志在指令钩子中检查），不会继续写文件或自动发起下一轮请求；工作区路径作为日志记录，工具回执和错误进入对话日志。
- 研究模式把静态规则前置成常驻规则卡（坐标/符号、常见 JSON Pointer、Lua 模板和结构化 memo 提示），`schema.md` 只在细节不清时按需查阅；`feedback` 保留上一轮回执，`earlier_feedback` 用有界预算保留更早轮次，旧回执压缩成一行元数据，超预算裁剪。同一文件内容未变且原回执仍在保留窗口内时，重复 `read`/`head`/`tail`/`json_read`/`json_browse`/`grep` 返回 `cached`、`unchanged`、`see_round` 摘要，原回执被淘汰后重新返回完整内容。
- 连续多轮没有成功转动、写笔记或成功运行 Lua 时，下一轮请求会附带 `stall_hint`（当前阈值为 6 轮），提醒模型先写最小验证/求解脚本或记录已确认事实。
- 研究工具只在研究模式的提示词、工具列表和分发中可见；视觉模式和外部 MCP 的工具清单、提示词里没有它们，直接调用会报未知操作。

离线验证（不需要模型密钥，不产生费用）：

```sh
cargo test --test agent_research
cargo run -q --bin cubex-agent -- --help
cargo test --test agent
cargo test --test mcp
```

`examples/research/demo.lua` 是最小演示脚本：读取 `puzzle/solved.json` 与 `puzzle/current.json`，只根据文件比较建议逆动作，把摘要写入 `summary.json`。`tests/agent_research.rs` 的 `end_to_end_demo_runs_same_script_on_two_games` 用同一份脚本在宿主分别设置 `R`、`U` 的两局三阶上运行，再通过 `twist` 复原并复读最终快照、脚本与教程。

桌面端的「Agent 模式」页可以新建多个 Agent 实例：在弹窗中选择已配置的模型和魔方后自动打乱并运行。左侧默认以浏览器式标签页查看各实例的实时魔方、步数和计时；关闭标签页不会结束模型或删除记录，可在「历史」窗口中搜索、筛选、恢复标签页或永久删除。控制面板底部是对话面板，可按实例查看模型的 memo、思考、工具调用与回执，并发送补充消息（随下一次请求交给模型）。关闭思考的实例在等待回复时显示「生成中」而不是「思考中」。模型运行期间魔方锁定，结束、出错或手动停止后可以手动转动。全局视图按实例数量排成网格显示全部实例的状态、步数和计时，点击任意画面回到标签页视图。每个实例的完整请求、响应、图片、事件与聊天记录保存在本机配置目录下的 `cubex/agent/runs/` 中。

## MCP 服务（外部 Agent 测试）

在设置页的「MCP 服务」标签页里可以开启、关闭并配置监听主机和端口，默认是 `127.0.0.1:3845`，配置保存在用户配置目录的 `cubex/mcp.json`。开启后桌面进程会在本地启动 Streamable HTTP MCP 端点 `http://127.0.0.1:3845/mcp`（`POST /mcp`），并绑定到当前魔方模拟界面的真实局面：人在界面里转层会同步到 MCP 的观察表，外部 Agent 调用 `twist` 等工具也会把新局面前推回界面。另提供 `GET /health` 供检查服务与当前魔方状态；关闭开关会停止监听。

外部 coding agent 可直接把下面的地址作为 HTTP MCP 服务加入配置：

```json
{
  "mcpServers": {
    "cubex": {
      "type": "http",
      "url": "http://127.0.0.1:3845/mcp"
    }
  }
}
```

MCP 的 `tools/list` 和内部玩家共用 `src/agent/tools.rs` 注册表，但只共享视觉模式工具；研究工具只加入研究模式的工具表，不出现在 MCP 的清单和提示中。外部客户端可直接调用 `sequence`，内部玩家继续使用每轮的 `actions`。资源 `cubex://agent/instructions` 提供当前魔方的 MCP 调用说明，`cubex://puzzle/current` 返回魔方 ID、序号和复原状态。笔记保存在配置目录的 `mcp-notes.db`，按 `global`、`puzzle`、`game` 隔离。

- `twist` 和 `sequence` 默认仅返回 JSON 回执，传 `"image":true` 附一张最终图（三阶为六面图）。`structuredContent.changed` 表示至少成功转动了一步。
- `sequence` 接受 1–8 步，例如 `{"moves":[{"axis":"A","region":1,"degrees":90},{"axis":"A","region":3,"steps":-1}]}`。每步任选 degrees 或 steps，符号始终以轴正端为准。示例对应三阶 R、L。遇到受阻、参数错误或复原立即停止，保留成功步骤。回执包含 executed、total、skipped、solved，失败时附从 1 开始的 failed_at 和 failed_move。skipped 只统计未尝试的后续步骤。
- 三阶 `sheet` 接受 `{"mode":"text"}`、`{"mode":"image"}` 或默认的 `{"mode":"both"}`。faces 为每面三行颜色字符串，edges 依次给出上、右、下、左的相邻面。图中左上角标面名，四边标相邻面。

以后给内部玩家新增观察类工具时，只需修改 `Command` 并在 `ToolSpec` 注册表中加入一项，内部提示词与 MCP 的 `tools/list` 就会同步更新（研究模式工具用单独的 `RESEARCH_TOOLS` 注册，不进入 MCP）；实现细节继续由共享的 `Toolbox` 和观察表承担。运行 `cargo test --test mcp` 可离线验证握手、工具列表、实时局面双向同步、图片返回、笔记和资源读取。

## TwistyLab 图库导入

`assets/twistylab.json` 收录 TwistyLab 图库中可玩且未在 pCubes 或内置魔方中出现的条目。重新生成时运行：

```sh
python3 tools/import_twistylab.py ../twistylab2pcubes/data/gallery.jsonl
```

导入器跳过 `pattern`、`wall` 和无分享码的条目，也跳过与 pCubes 同名或同一魔方的别名（例如 Starminx I、Dreidel Curvy Copter）。每个条目保留原始分享码，并在 `geometry` 字段保存三维面片和贴纸槽位映射；重新运行导入器会保留已有条目的 `geometry`。`cubex-twistylab` 展开 `Basic`、`Invert` 和任意长度的 `Combine`，并保留捆绑组、碰撞环与占位规则。运行 `cargo test --test twistylab` 验证 45 个图库魔方都能加载、显示，并对每个可执行打乱步骤做逆转复原。

## Agent 图片观察

在项目根目录启动无窗口的单局会话。下面的示例先由宿主做一次 `u`，然后查看傀儡的操作图、比较两种握法、试转并复原。每行命令返回一行 JSON，`image` 指向 512 × 512 的 PNG。可在每次收到结果后再发送下一行。

```sh
cargo run -q --example observe -- puppet target/puppet-demo u <<'EOF'
{"op":"look"}
{"op":"controls"}
{"op":"grip","name":"U"}
{"op":"grip","name":"u"}
{"op":"turn","name":"R'"}
{"op":"turn","name":"u'"}
EOF
```

参数依次是魔方 ID、输出目录、可选的初始动作列表。可选 `3x3`、`puppet`、`bagua`、`pyraminx`、`megaminx` 等，完整列表见 `cubex::cubes()`。重复使用目录会覆盖同名图片。初始动作只给宿主，模型只接收图片和回执内容，宿主读取图片后可以去掉路径。Rust 宿主也可直接调用 `cubex::observation::Table::apply` 取得 PNG 字节和回执。

| op | 其他字段 | 返回画面及行为 |
|---|---|---|
| look | | 当前视角的正交投影，保留切缝和贴纸图案 |
| reference | | 同视角的模型初态，供对照，局面不变 |
| controls | | 每条轴标一个代表动作，箭头表示该动作在画面中的方向。`axes` 按图中标签列出同轴记号，包含可能受阻的动作 |
| grip | name | 选区保持原色，其他区域变暗。方向按当前画面标为 cw、ccw 或 edge_on，侧对转轴时直箭头表示近侧的运动方向。返回角度或停位步数 |
| along | name | 正对动作轴，回到标准倍率，适合核对方向 |
| orbit | yaw, pitch | 相对当前视角转动，单位为度。正值分别向右、向上观察，重新居中 |
| opposite | | 水平绕到背面 |
| zoom | x, y, factor | 把当前图中归一化坐标 (x, y) 移到中心，左上角为 (0,0)，右下角为 (1,1)，绝对倍率 1 到 6 |
| reset_view | | 恢复默认相机 |
| turn | name | 在同一局面真实试转一次，用原视角返回结果。`outcome` 为 applied 或 blocked |

几何命令与上表共用同一局面。模型使用几何命令和通用观察命令，旧式动作名供宿主使用。

| op | 其他字段 | 行为 |
|---|---|---|
| axes | | 显示当前可见轴端和正转箭头，列出各轴的区域与标称角度或卡位，包含可能受阻的握法 |
| face | axis, side | 正对轴的正端 1 或负端 -1 |
| hold | axis, region, degrees 或 steps | 预览指定握法，图中箭头按当前视角显示 |
| twist | 同上 | 实际尝试旋转，成功时返回带符号的实际角度 |
| sheet | | 三阶固定六面图，上排为上、前、右，下排为下、后、左，保留交互相机 |

例如 `{"op":"twist","axis":"A","region":1,"steps":-1}`。从正端看正角度为顺时针。固定角度的区域可用 ±1 步指定相应方向最小角度。三阶 A、B、C 正端依次指向右、上、前，区域 1、2、3 从正端排到负端。异形魔方从各自初始结构编号，旋转后标记随轴移动。使用 hold 核对区域。

`solved` 始终描述当前实际局面。操作名区分大小写，按原记号执行，调整视角后不改名。握持显示请求的空间切层，可能切过一整块，也可能有其他层会跟着转。只有 `turn` 和 `twist` 会判断机械限制和联动。每次请求独立选择显示方式，预览之后仍需明确传入转动记号。未知动作和无效参数返回 `error`，后续命令仍可继续。

## pCubes 元数据

从项目根目录运行以下命令，用 Python 3.8+ 标准库导出 UTF-8 JSON 目录。

```sh
python3 tools/import_pcubes.py ../pCubes/Puzzles > catalog.json
```

每条记录的 `source` 是相对于输入目录的路径。原始文件版本保存在 `version`，`fields` 下各字段均为字符串数组，保留多条菜单和链接。缺少 Interface 或菜单的文件列在 `skipped`，解析失败的文件列在 `errors` 且命令返回非零状态。默认只读取 XML 元数据，导入过程不会执行魔方脚本。

## 无界面试转

`cubex-twistylab` 从标准输入读取 TwistyLab v1 分享码或分享接口的 JSON 响应。支持基本循环、逆转、同一基本转动的二次组合、连体组和离散碰撞轨道。默认使用离散规则，忽略附带解法和显示模型。

以下示例使用 [傀儡 1 号分享](https://twistylab.app/api/shares/IV3ddVOhDKHn) 去掉解法后的离线样本。省略 `--solved` 时从分享局面开始。

```sh
cargo run -q -p cubex-twistylab --example play -- --solved u "R'" R2 < crates/cubex-twistylab/tests/puppet.code
```

做完 `u` 后，`R'` 被挡，局面保持不变。随后 `R2` 沿 `R` 方向通过。输出的有符号步数表示在碰撞轨道上走了多少格。显式指定方向可调用 `Session::play(Motion { ... })`，自动选择可行方向可用 `play_named`。

原生三维谜题通过 `cubex_core::assembly::Assembly` 定义。每个刚体分别提供选层体积、碰撞凸多面体和显示表面。调用 `preview` 可取得参与转动的零件，或跨层原因、首次发生阻挡的接触角（弧度）。默认复原判定要求每个刚体回到初始位置和朝向。参见 [偏心轴与凸起碰撞示例](crates/cubex-core/tests/assembly.rs)。

傀儡 1 号还支持用 `--geometry` 独立试转。程序从形状、贴纸和捆绑信息构建 20 个刚体，按三维运动路径检查阻挡。大写转单层，小写转两层。这里的半转必须指定方向，`R2` 沿 `R` 转，`R2'` 沿 `R'` 转。

```sh
cargo run -q -p cubex-twistylab --example play -- --geometry --solved R u "R'" "R2'" R2 < crates/cubex-twistylab/tests/puppet.code
```

第一步 `R` 会跨过连体块。完成 `u` 后，`R'` 和 `R2'` 起转就会碰到另一块，`R2` 能转过去。输出的接触角使用度数。模型保留外层方格的完整尺寸，收窄了内层碰撞体以预留转动空间。分享码没有实物倒角和装配间隙，接触角只适用于这个模型。

## Assembly 快照与回放

宿主在创建会话前调用 `assembly.snapshot("模型名@定义版本")` 保存初态。快照包含零件位姿、随动坐标系和各层停位相角。对局结束后用 `Replay::new(initial, session.events())` 收集有方向的动作、成功或受阻结果及每步复原状态。快照和回放均可用 serde_json 保存。

读取时由宿主加载同版定义，调用 `assembly.restore(id, &snapshot)` 恢复局面，或调用 `replay.verify(id, &assembly)` 重放并返回会话。结果不一致时返回首个差异的事件下标，从零开始。版本标识由宿主管理，恢复检查数据结构和数值，不验证局面的可达性。参见[随动轴与受阻回放测试](crates/cubex-format/tests/layers.rs)。

## pCubes 几何导入

使用 `--geometry` 把支持的连体魔方和平面切割模型写入目录条目的 `definition` 字段。下列命令依次生成目录、批量检查试转和逆转、在 B1 上试转。

```sh
python3 -B tools/import_pcubes.py ../pCubes/Puzzles --geometry > catalog.json
cargo run -q -p cubex-format --example catalog -- catalog.json
cargo run -q -p cubex-format --example catalog -- catalog.json Cubic/Bandaged/Bandaged-2/B1.xml R U "U'"
```

批量检查区分机械回到初态和满足复原规则。Masterdoderhombus Truncated 的银色（#AAAAAA）、Diametric Hexahedron Pocket 的橙色（#FF6000）、Evil Umbrella 的白色（#FFFFFF）在初态就各自朝向多个方向。这三个 XML 均使用默认同色同向规则，因此初态也会报未复原。检查器会列出冲突颜色。

Axis of Insanity、Matrioshka 2、Tower Cube 和 Hexacle Cube 也有初态同色多向的情况。Curse 则相反，忽略含隐藏边的面后，12 种颜色各只有一个参与判定的面。检查器会报告每种颜色仅属于一个刚性零件且方向判定恒成立的模型，并跳过无效的打乱搜索。

若正向首步都保持复原，检查器会尝试双向动作，最多搜索 4 步、5000 次尝试，并验证逆转。例如 Jet Diamond 的前三步可打乱，后三步回到初态。

```sh
cargo run -q -p cubex-format --example catalog -- catalog.json "Other forms/Platonic solids/Octahedron/Face Turning/Jet Diamond.xml" A0L0 "A2L0'" A1L0 "A1L0'" A2L0 "A0L0'"
```

B1 的右层被连体块卡住，随后上层可以转动并转回。高阶模型可用 `2R` 选右起第二层，`Rw` 选右侧两层，`3Rw` 选右侧三层，`2-3R` 同时选右起第二、三层。选层跨过连体块时需要显式选择更宽的范围。

导入器静态解析标准三轴模板中的 `ParseTxt` 长方体和外壳自动补齐规则。额外切割、隐藏或其他自定义操作会在这类条目中留下 `geometry_skip`。原版操作宏不参与试转。坐标以小块边长为单位，从 pCubes 的 (x, y, z) 转为 (x, z, -y)。

平面切割模型支持多个凸 `Part`，也可以从相邻的 `Figures` 目录、`Puzzles` 子目录或当前拼图所在目录读取 XML 模板。解析相对路径后，模板必须位于 `Figures` 或 `Puzzles` 内。`LoadFrom` 支持用表达式传入尺寸、偏移和颜色等参数，每次加载都会在展开模板前重新求值。导入器解析数值赋值、数组、四则运算、幂、常用数学函数、有限的 `for` 循环和 `if not VarExists` 默认值。脚本声明有步数上限，几何脚本包含文件限定在 `Figures/Scripts` 下。源坐标保留原始长度单位，方向转换同上。`Color="-1"` 表示没有贴纸的裸面，用于鬼魔方和曲线直升机等先建素体再切割着色的模型；`palette` 存放按贴纸编号排列的 RGB 十六进制字符串。

支持固定轴、偏心轴、随动轴、逐层转角、固定层、联动层和按顺序执行的 `SplitByAxes`、`Split`、`Cut`，建模过程中可以用 `RemoveGrayParts` 去掉可见的无贴纸块。导入器按顺序展开 `Figure` 内的 `Macro` 和 `ExecMacro`，也展开 `Part` 的 `Vertices` 和 `Faces` 中的 `ExecMacro` 与 `Script`；参数在重复执行前绑定一次，嵌套深度和总步数受限。纹理及不支持的脚本会留下 `geometry_skip`。导入器按 XML 的 `Procedures CheckSolved` 选择复原规则，省略时采用 pCubes 默认的同色同向判定。

`Cylinder` 和 `Circle` 沿用 pCubes 的 64 等分。圆柱由 `base`、`top` 和 `radius` 定位，`sticker` 指定侧面颜色，`caps` 按底面、顶面排列。圆片使用 `base` 指向 `center` 的方向作为法线，切割后仍为单面，厚度为零。

`Face` 的 `InvisibleEdges` 按顶点顺序转换成每个面的 `hidden_edges` 数组。编号从 0 开始，表示从该顶点到下一顶点的边。隐藏边保留面色和拾取区域，同色同向和共面计数忽略含隐藏边的面。切割的 `hide_rim` 按负侧、正侧排列，支持布尔值控制整圈或用整数按位隐藏边。每一侧从源面顺序中第一条截线的反向边开始编号，并同步更新相邻面。

平面切割模型按 XML 顺序从零编号转轴，每根轴从负端到正端依次给层编号。`A0L1` 对应第 0 根轴第 1 层，按该层声明角度的负值转动，后缀 `'` 反向。下面的 Skewb 示例生成 14 块，沿两根轴分别转动 120° 后逆序复原。

```sh
cargo run -q -p cubex-format --example catalog -- catalog.json "Other cubes/Vertex Turning/Skewb/Skewb.xml" A0L1 A1L1 "A1L1'" "A0L1'"
```

带有 `JumbleAngle` 或 `AvailableAngles` 的模型还可以用 `~` 沿负方向走到下一个合法停位，用 `~'` 沿正方向走。若原始步长是整圈，普通记号直接走到下一个停位。以下示例在直升机魔方上先绕第 3 根轴转约 −70.53°，再绕第 0 根轴转 180°，最后逆序复原。

```sh
cargo run -q -p cubex-format --example catalog -- catalog.json "Other cubes/Edge Turning/Helicopter cube/Helicopter cube.xml" A3L1~ "A0L1'" A0L1 "A3L1~'"
```

## Cubex 几何定义

独立的 `definition` JSON 也可以交给 `cubex_format::load`。版本 1 的 `parts` 为刚体列表，每个刚体用 `surface` 指定一组长方体或凸多面体，可分别提供 `logical` 和 `collision` 覆盖默认选层体积和碰撞体。每个长方体用 `min`、`max` 表示两个对角，`stickers` 按 +X、−X、+Y、−Y、+Z、−Z 排列，裸面填 null。`turns` 中每项指定轴 `axis`、轴上一点 `pivot`（默认原点）、沿单位轴的选层区间 `min` 到 `max` 和记号到右手有向角度的映射 `degrees`。

凸多面体用 `vertices` 列出坐标，`faces` 为每个面沿边界排列的顶点下标，从零开始。`stickers` 按面顺序给出，可省略。加载时检查封闭性、平面性和凸性，自动将法线朝外。转层范围的 `min` 或 `max` 填 `null` 表示这一侧无界。

在只有一个实体的 `surface` 上可以添加 `cuts`，每次切割作用于此前保留的所有块。平面由 `normal` 和 `point`（默认原点）确定。`keep` 默认为 `both`，也可用 `positive` 保留法线指向的一侧，或用 `negative` 保留另一侧。切割的 `stickers` 按负侧、正侧分别设置新截面的贴纸，默认裸面。相切不产生新面。`remove_bare: true` 会在所有切割结束后移除无贴纸块。每块独立转动，切割前的实体不能同时指定 `logical`、`collision` 或 `unmarked_axis`。

[四面体示例](crates/cubex-format/tests/cuts.rs) 演示了斜切、截面着色和绕体对角线转动。运行 `python3 -B -m unittest discover -s tools` 检查迁移器。

需要自动扩层的模型使用 `axes` 和 `selections`，与严格选层的 `turns` 二选一。[分层示例](crates/cubex-format/tests/layers.rs) 展示了这组字段的用法。

- 每根轴用 `normal` 和可选的 `pivot` 定位。`distances` 是相对轴心沿单位轴的切面距离，按升序列出。`stops` 按层列出相对初始位置的绝对停位角度，每层包含 0°，空数组表示固定层。
- `connected` 中的每组层号会联动。转动前，内核按当前刚体跨越的切面和联动组反复扩层，直到选层稳定。选中固定层或整根轴的全部层时会拒绝转动。
- 选中 `follow_layer` 或带动 `follow_part` 指定的刚体时，整套轴跟着转，未移动的层在新坐标系里反向计角。刚体序号从 0 开始，按切割和移除裸块后的顺序确定。
- `selections` 把记号映射到轴号 `axis` 和初选层号数组 `layers`。用 `degrees` 指定有向角度，或用 `steps` 指定一圈内沿正负方向走过的共同停位数。`Assembly::plan` 给出通过碰撞检查后的实际转轴、轴心、弧度、层号和刚体序号。

## 按顺序建模

版本 1 定义可用顶层 `builder` 指令数组代替 `parts`。加载器按顺序执行指令，将成品交给 `Assembly`。下面的例子先把方块沿 X 轴分成两层，隐藏左层，转动右层后偏心切一刀。撤销转动会让两个新块一起转回，保留截面贴纸，最终得到三块。

```json
{
  "version": 1,
  "builder": [
    {"add":{"min":[-1,-1,-1],"max":[1,1,1],"stickers":[0,1,2,3,4,5]}},
    "split_by_axes",
    {"hide_layers":{"axis":0,"layers":[0]}},
    {"turn":{"axis":0,"layers":[1],"degrees":90}},
    {"cut":{"normal":[0,1,0],"point":[0,0.25,0],"stickers":[6,7]}},
    {"undo":1},
    "show_all"
  ],
  "axes":[{"normal":[1,0,0],"distances":[0],"stops":[[0,90,180,270],[0,90,180,270]]}],
  "selections":{"R":{"axis":0,"layers":[1],"degrees":90}}
}
```

- `add` 接受长方体或凸多面体。`cut` 沿用静态切割的参数。`cut_axis` 用 `axis` 和 `plane` 引用当前轴系的切面，两者从零编号。`split_by_axes` 按轴顺序分割。
- `hide_all`、`show_all`、`invert_visibility` 改变可见性。`hide_negative` 隐藏完全处于指定平面负侧的块。`hide_layers` 默认要求整块落在选层内，设 `any` 为 true 时只需部分层匹配。`hide_containing`、`remove_containing` 接受点坐标数组，命中任意一点即可。位于公共边界上的点会选中相邻两块。
- 切割、`remove_visible` 和 `remove_bare` 只作用于可见块。隐藏块跟随转层，完工时仍隐藏的块保留选层体积和碰撞体。
- `turn` 使用层号、联动关系和合法停位，建模过程允许未完成的材料相互穿过。`undo` 只撤销转层。`rotate` 用 `normal`、`pivot` 和 `degrees` 旋转整体，`translate` 用位移向量平移整体，两者同时移动轴系。导入的宏用 `snap` 对齐最近共同停位，固定层不动，`undo_up_to` 最多撤销已有的转层记录。
- Rust 中通过 `cubex_core::assembly::Builder` 建模，`visible()` 可查看中间几何，`finish()` 返回成品刚体和转轴。桌面端可直接用 `cubex_format::load` 或 `Definition::build` 得到 `Assembly`。构造过程不会写入玩家的 `Session` 事件。

## 复原判定

定义顶层可设置 `solved`，也可用 `Assembly::with_solved_rule` 指定。每次尝试后，`Session` 都把当前判定记入事件的 `solved` 字段。批量检查另用 `Assembly::is_home()` 验证刚体、转轴坐标系和停位角度全部回到初始状态。对于有特殊目标的谜题，初始状态也可能未满足目标。

| `solved` 的 JSON 值 | 达成目标的条件 |
| --- | --- |
| `"strict"`（默认） | 所有刚体的位置和朝向回到初始值 |
| `"rigid"` | 所有刚体相对位置和朝向复原，允许整颗魔方一起转动和移动 |
| `"color_directions"` | 同色贴纸的法线方向一致 |
| `"color_axes"` | 同色贴纸的法线平行，允许反向 |
| `{"plane_count":6}` | 所有贴纸恰好落在 6 个有向平面上，适用于镜面魔方。平行但高度不同的平面分开计数 |
| `{"directions_or_plane_count":6}` | 同色同向，或贴纸所在的有向平面数等于 6 |
| `"monochrome_planes"` | 每个有向平面上的贴纸只有一种颜色 |
| `"distinct_colors"` | 每个有向平面上的贴纸颜色互不重复 |
| `"pattern"` | 按随动轴坐标系比对初始贴纸的顶点平均位置、法线和颜色，允许外观相同的块互换 |
| `"color_pattern"` | 按 `pattern` 比对，允许对全部贴纸作一次统一的颜色置换 |

前两种可在刚体上用 `unmarked_axis` 忽略沿指定初始轴的自转。`rigid` 需要至少一个有方向标记的刚体作参照。其他规则只读 `surface` 的贴纸，忽略裸面。图案规则不比较贴纸轮廓或贴图的旋转角，同位置、同法线的多张贴纸按颜色和数量比较，允许换色时仍要求全局映射一致。

导入 `CheckSavedStates` 时支持在几何生成完毕后用 `SaveSolvedState` 保存一个图案，映射到 `color_pattern`。保存后可整体旋转或平移模型及其参考轴。多套不同目标或保存后重新切割的模型超出此导入范围。下列命令分别演示镜面外形与四色图案，两次跨轴转动按相反顺序撤回后均显示 `solved = true`。

```sh
cargo run -q -p cubex-format --example catalog -- catalog.json "Other cubes/Vertex Turning/Skewb/Skewb Bump.xml" A0L1 A1L1 "A1L1'" "A0L1'"
cargo run -q -p cubex-format --example catalog -- catalog.json "Other cubes/Vertex Turning/Skewb/Skewb-F (4 colors closed).xml" A0L1 A1L1 "A1L1'" "A0L1'"
```

## 桌面魔方目录与批量自检

桌面端把所有能加载的 pCubes 定义压缩保存在 `assets/pcubes_catalog.json.gz`。目录文件第一行是名称、菜单、作者和原文件路径等元数据，之后每行是一个带调色板的 Cubex 定义。生成步骤如下：

```sh
python3 -B tools/import_pcubes.py ../pCubes/Puzzles --geometry > .local/catalog.json
python3 -B tools/build_catalog.py .local/catalog.json assets/pcubes_catalog.json.gz
```

`build_catalog.py` 会去掉已有内置精选条目的重复模型，以及 41 个不保留的模型：2 个所有转动都被挡住、9 个 `CheckSavedStates` 没有保存状态、30 个初态同色多向。当前桌面目录 5768 项。运行 `tools/self_check.sh [../pCubes/Puzzles]` 可一次完成 Python 单元测试、完整目录试转逆转检查，以及桌面目录逐项加载、首步转动、逆转回初态的检查；传入 Puzzles 目录时会先重新生成目录，否则使用已有的 `.local/catalog.json`。也可以单独运行 `cargo run -q -- --check-catalog` 检查打包的桌面目录。

运行 `cargo run --release -q -- --audit-desktop > desktop-audit.jsonl` 可检查打包目录。每行记录来源、名称和 issues，存在待检查项时退出码为 1。默认视角下检查非空画面，按 8 像素间距采样拾取和普通拖动，验证一次可执行拖动能带动命中零件并逆转。另用固定种子执行六步桌面打乱，逐步逆转并检查机械归位和复原标志。采样未命中可能与视角有关。通过检查仅代表该路径成功，遮挡、全部转轴和完整打乱仍需专项验证。
