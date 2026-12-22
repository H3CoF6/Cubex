# Cubex Agent 研究模式验收

**2026-12-22 首版 A1–A8 独立验收通过。** 见 [最终签收](#最终签收) 和 [实施清单](TODO.md)。下文保留各轮问题、整改和复测过程。

## 执行方式

首版 A1–A8 均须通过。离线测试使用临时目录、固定局面、模拟模型响应和真实 Cubex 内核，不需要模型密钥。用仓库现有的 `tests/agent.rs`、`tests/mcp.rs` 和 `tests/observations.rs` 作回归参考。建议将新增集成测试集中在 `tests/agent_research.rs`，如分散在其他位置，交付时注明实际命令。

```powershell
cargo fmt --all -- --check
cargo test --test agent_research
cargo test --workspace
cargo run -q --bin cubex-agent -- --help
```

首次构建可正常获取 Cargo 依赖。测试自身须可离线运行。桌面验证沿用 `cargo run --bin cubex`，可用本地模拟响应服务或等效测试夹具。不要为了验收自动调用付费模型。

## A1　文件可用且能对应真实局面

- [x] 从同一个 `Board` 导出定义、展开数据、复原态与当前态。脚本仅靠工作区及格式说明即可关联零件或槽位、理解动作方向、判断版本是否对应。用独立的内核观测核对数据，不能只检查 JSON 能解析。
- [x] 下表每行至少覆盖复原、合法转动后、逆转后三个时点。姿态比较容许浮点误差和四元数正负等价，复原以原引擎 `is_solved()` 为准。

| 实例 | 必查证据 |
|---|---|
| 三阶 | 从 `R` 开局，54 格与 `sheet` 一致。转相机后不变，`R'` 后复原。 |
| 斜转 | `parts` 的切割结果和当前零件可逐一关联，实际动作改变预期零件。 |
| 大雁八卦 | `builder` 展开为 146 个零件。执行 `A0L1` 后参考系随动，`A2L2` 轴方向与内核一致，逆转恢复。 |
| Wall 与目录 pCubes | 分别选 Wall、一项旧式 `turns` 配置，记录目录 ID 与动作。校验动作、停位和零件变换。 |
| 傀儡一号 | 初始复原态与嵌入分享码的保存局面分离。执行 `u` 后 `R` 合法、`R'` 受阻，`R2` 与 `R2'` 分开验证。贴纸和捆绑位置与独立离散模型逐步核对。 |
| TwistyLab 图库 | 至少一项带捆绑的样本。提供名称、动作与实际变化的捆绑位置。贴纸与引擎一致，展开动作可核对。若图库没有适合的条目，补离散夹具并另测真实图库实例。 |

## A2　状态时效与一致性

- [x] 同一批动作中依次读版本、成功转动、再次读版本，第二次读取已反映转动。相机变化、笔记、文件操作、Lua 计算和完全受阻均不改变局面版本。
- [x] 批次中先成功再受阻，下一轮看到成功部分，未执行的动作无副作用。复原即停时磁盘最终状态正确。覆盖 CLI 和桌面同步路径。
- [x] 模拟状态导出失败，读取返回明确错误，恢复后能读到最新版。读取期间无半个 JSON。定义和复原态在整局中保持稳定。

## A3　大数据直读与多轮修改

- [x] 通过真实工具分发完成建目录、写脚本、引用模块、执行、局部编辑、再次执行。第二次结果随修改变化，未编辑内容保持一致。零命中和多命中不会误改文件。退出 Lua 后中间数据仍可重读。
- [x] 准备至少 1 MiB、超过单次回执上限的单行 JSON，在末尾放唯一标记和已知数值。Lua 从文件计算条目数或汇总值，仅返回统计结果。检查模拟模型**实际收到的下一轮请求**，确认存在正确结果，未自动附上原文件、标记、整段脚本或大表。首次请求也不得预装完整定义和状态。
- [x] 同一文件用分页、首尾、搜索、JSON Pointer 定位目标。测试中文、多字节边界、超长行、空数组、缺失字段和非法 JSON。截断可识别且可续读。显式请求小片段时可得到该片段。

## A4　权限与隔离

- [x] 在临时目录布置两局同名文件与假的 `host.json`、日志、伪密钥标记。各局只能读到自己工作区数据。定义和状态中没有 setup、保存解法、请求凭据或旁局内容。宿主仍能更新只读状态。
- [x] 对文件工具、Lua 读写、模块导入使用同一组隔离测试。覆盖父目录、绝对路径、Windows 盘符与目录联接、指向工作区外的链接及只读区写入。检查操作被拒绝、外部文件保持原样、错误无敏感内容。平台受限的用例记录在哪个环境完成复核。
- [x] Lua 无系统进程、宿主环境、网络、原生模块及任意文件访问能力。多实例并发写入同名路径互不覆盖。配额失败保留原有数据，正常小任务可继续。

## A5　运行时、错误与取消

- [x] 验证 Lua 数学、位运算、JSON 和二进制往返。分别执行脚本和短代码，检查输出、返回值、耗时。语法错误和运行错误能定位到文件与行号。
- [x] 在小额度测试环境分别触发计算超时、内存超限、超量输出和过大文件读取，记录实际阈值与结果。超时测试自身有外层截止时间。错误可控，回执受限，随后可执行一个正常脚本。
- [x] 桌面运行长循环时视图和停止按钮仍响应。记录停止到任务退出的时间，核实实际中止计算，停止后没有继续写文件或自动发起下一次模型请求。旁局继续正常运行。

## A6　Agent 确实能够使用回执

- [x] 用模拟响应驱动 `run` 和 `run_live`。首轮写入有已知错误的脚本，第二轮断言真实请求中有文件、诊断及行号，再局部修改并重跑。第三轮能读取成功结果。结果必须进入模型反馈，仅写日志不算通过。
- [x] 新工具不增加实际转动数、受阻数，不更改当前图像或伪造复原。已有每轮动作上限、错误中断、预算、笔记和真实转动检查继续生效。脚本返回 `solved=true` 不会结束未复原局面。

## A7　入口与兼容性

- [x] CLI 帮助、桌面新建页可发现研究模式。分别验证默认视觉模式、显式研究模式、同局多轮、历史记录与重新启动的目录归属。桌面可定位工作区和查看回执。
- [x] 研究工具在视觉模式及 MCP 的提示、工具清单中不可见，直接调用也不可执行。验证已有 MCP 观察、转动、笔记继续可用。历史局没有工作区时仍可打开。

## A8　端到端交付演示

用同一份示例脚本跑两局三阶，宿主分别设置 `R`、`U`，不将动作传给脚本。脚本允许只识别这两种局面。此项验证数据链路，求解难度不计分。

1. 模拟 Agent 在空工作区写入脚本，直接读取 `solved.json` 与 `current.json`，返回下一步，并保存局面摘要。
2. 验证两局分别建议 `R'`、`U'` 或等价动作，同一份脚本的内容一致。通过文件工具保存含判断依据、方向与操作的 `tutorial.md`。
3. 将建议转换为现有 `twist` 操作。由 Rust 引擎执行并确认两局均复原。结束后复读最终快照、脚本和教程，核对输出与真实事件。

- [x] 提交可复跑命令、示例脚本或测试夹具、两局结果及文档。不得依赖本机既有研究文件或模型在线响应。

## 验收记录

实现者自测记录（Windows，Git Bash；离线测试用模拟模型响应，未调用真实模型）。验收结论仍待验收者独立复跑后填写。

| 项目 | 结论 | 证据或问题 |
|---|---|---|
| 交付版本、平台、Rust / Lua 版本 | 自测完成 | 2026-12-22，Windows；当前 Rust 工具链；mlua 0.11（Lua 5.4，`lua54` + `vendored`）。 |
| A1–A2 定义与状态 | 自测通过 | `tests/agent_research.rs`：`classic_export_matches_engine`、`skewb_wall_bagua_and_puppet_exports_match_engine`、`old_turns_catalog_and_twistylab_bandage_exports`、`revision_and_batch_semantics`、`export_failure_is_explicit_and_recovers`。Puppet 当前贴纸和捆绑用机械定义初始离散状态加已应用动作回放；分享码离散规则没有 `R2'` 键，导出回放时把 `2'` 归一到 `2`，R2 与 R2' 的差别只在几何与引擎层验证。 |
| A3 文件与上下文 | 自测通过 | `file_tools_modules_edit_and_paging`、`big_single_line_file_is_summarized_without_leaking_into_context`（约 1.4 MiB 单行 JSON，统计结果进入第二轮请求，且请求不含末尾标记或大表）。 |
| A4 权限与隔离 | 自测通过 | `workspace_isolation_paths_and_quotas`（含 Windows 目录联接 `mklink /J` 被拒绝、外部文件不变）；Lua 屏蔽列表见 `src/research/lua.rs`，测试覆盖越界读写、只读 `puzzle/` 与配额失败保留原数据。文件写入使用同目录临时文件原子替换，无共享全局状态。 |
| A5 资源与取消 | 自测通过（离线性） | `lua_errors_limits_output_and_cancellation`：数学、位运算、JSON 和二进制往返；语法与运行错误的文件和行号；80ms 超时（带外层截止）；1 MiB 内存上限；32 字节输出和返回值截断；64 字节读取上限；共享取消标志中止死循环且不写文件。桌面停止按钮的响应时间与视图保持响应未做 GUI 实测。 |
| A6–A7 接线与回归 | 自测通过（离线性） | `run_loop_uses_research_feedback_and_keeps_twist_semantics`、`run_live_uses_research_feedback_and_emits_receipts`、`research_mode_is_opt_in_for_cli_prompt_registry_and_mcp`、`src/agent_mode.rs::legacy_history_without_workspace_mode_still_loads_as_visual`；`--help` 含 `--research`。桌面新建页复选框和历史恢复未做可视化复核。 |
| A8 双局演示 | 自测通过 | `examples/research/demo.lua`；`end_to_end_demo_runs_same_script_on_two_games` 用同一份脚本在设置 `R`、`U` 的两局分别建议 `R'`、`U'`，经 `twist` 复原并复读最终快照、脚本和 `tutorial.md`。 |
| 格式、完整测试、桌面复核 | 部分完成 | `cargo fmt --all -- --check`、`cargo test --test agent_research`、`cargo test --workspace`、`cargo run -q --bin cubex-agent -- --help` 均通过；桌面 GUI 人工复核未执行，待验收者补做。 |
| 总结论及剩余问题 | 待验收 | 离线验收用例全部通过；剩余：桌面 GUI 可视化复核、真实付费模型自主研究未验证、Puppet 离散导出对 `R2'` 的回放归一化限制。 |

## 独立复核

基线 `907f41c` 加交付工作树，Windows，Rust 1.100.0，mlua 0.11.6，Lua 5.4。格式检查、14 项研究测试和 CLI 帮助均通过。独立补测 9 项中 3 项通过、6 项失败。A1、A2、A3、A6 仍有可复现问题，首版暂不签收。A4 已有离线用例通过，A5、A7 的桌面路径已抽查，A8 双局反馈链路通过。全程使用本地模拟响应，未评估真实模型自主求解能力。

### 需要整改的复现项

每行测试名省略 `review_` 前缀。先修复前四项，再补齐后两项。修复应保留实际行为断言。接口改名可同步调整取值路径。

| 用例 | 实际结果 | 复验条件 |
|---|---|---|
| A1 `puppet_public_direction` | 在 `u` 后读取 `assembly.moves.R.motion.degrees` 得到 −90。用 Puppet 的 B 轴区域 1 执行 −90 受阻，+90 才是合法的 R。三阶已转换符号，Assembly 导出的是内部右手角，schema 却统一说明正值顺时针。 | 在 `src/research/puzzle.rs` 区分物理角与公开动作。给出可执行的 axis、region、degrees 或 steps 映射，核对正逆转、两条半转路径和随动轴。 |
| A1 `puppet_snapshot_without_history` | 用 `Table::from_boards` 装入真实 `u` 局面，不提供历史。几何已变，`state.discrete.stickers` 仍等于复原态。常规 CLI 和桌面传入历史会掩盖此问题。 | `src/research/mod.rs` 应根据实际姿态和槽位映射生成贴纸与捆绑。不要依赖 setup 或在失败时尝试反方向、大小层替换。无历史与有历史的同一局面应一致。 |
| A6 `no_image_stop` | 从 R 开局，同一批先 `R'` 且 `image:false`，再 U。第一步回执已复原，第二步仍被执行。 | `src/agent/mod.rs` 的 `Player::solved` 读取旧视图。以真实棋局判定复原，两个运行循环都应只执行第一步并结束。这段逻辑在基线已有。 |
| A2 `final_write_failure` | 按已有故障夹具在最后一转前将临时局的 `current.json` 换成目录。最终状态没有写出，结果仍为 solved，事件与结果没有导出错误。 | `ResearchSession::note_board_change` 不再丢弃 flush 错误。保留真实转动事实，明确报告持久化失败，恢复后可重试，覆盖没有下一轮读取的情况。 |
| A3 `next_in_feedback` | 读取 9000 字节单行文件，下一轮请求只剩截断的 `receipt_preview`，缺少可用的 `content` 和 `next`。 | `bounded_feedback` 应按实际交付内容分页，保留路径、截断标记和准确字节游标。测试通过连续请求拼回原文，含中文。 |
| A1 `expanded_identity` | 斜转的 `current.json` 有定义 ID，`expanded.json` 缺失。 | 在展开文件同步格式版本、魔方 ID 和定义 ID。定义标识需体现机械几何及判据变化。 |

**同批代码复核。** `assemble_definition` 对 pCubes 仅导出整理过的 Assembly 规则，未保存原始构造定义。`solved_rule_name()` 丢失 `PlaneCount(n)` 等规则的参数，已保存图案也无法从名称还原。请按 T1 补机械源数据和完整判据，增加带参数和已保存图案的目录样本。初始化时 `build_definition` 已返回展开数据，随后又调用一次 `build_expanded`，建议复用以减少大魔方开销。

### 通过的补测与桌面证据

- `review_puppet_directed_roundtrip` 验证了 `u R2 R2'` 的最终贴纸和捆绑与 `u` 一致。终点一致不代表沿途都能转。分享码的同名半转带有 `[8,-8]` 两个有向步数，机械路径仍需按方向验证。
- `review_bagua_lua` 在默认额度下从 2,440,268 字节的展开文件读取 146 个零件。`review_two_live_suggestions` 使用相同 Lua 脚本和模拟 `run`，从下一轮实际反馈选择轴，分别解开 R 和 U 两局并写出教程。
- 使用隔离配置启动桌面程序，指向本机模拟服务。确认默认未选研究模式，勾选后有工作区路径，脚本先写入运行标记再持续循环。新建、重启两次都能通过“结束实例”中止，事件为 `cancelled`、结果为 `stopped`，每次只有一次模型请求。重启时从按下按钮到结果落盘约 72 毫秒（单次测量）。重启工作区位于独立子目录，历史窗口可重新打开标签。见 [停止后截图](gui-stop.png)，本机目录前缀已遮盖。未单独计量并发实例的界面响应。
- 全仓测试在默认本机环境失败，`src/desktop_tests.rs:242` 预期 60 步，实际 75 步。独立空配置下全仓通过。在独立配置把 `scramble_ratio` 设为 0.97 即复现相同差异。该测试依赖桌面偏好，建议固定测试比例。不要改用户设置来通过测试。

### 复跑补测

从仓库根目录运行。补测文件引用交付测试的辅助函数，临时复制到 `tests/` 后执行。脚本只清理本次创建的副本，保留原始补测文件。若修复时采用等价接口，核对实际输出并更新对应断言。

```powershell
$probe = Join-Path $PWD 'tests/accept_research_review.rs'
$created = $false
try {
    [System.IO.File]::Copy((Join-Path $PWD 'docs/agent-mlua/recheck.rs'), $probe, $false)
    $created = $true
    cargo test --locked --offline --test accept_research_review review_
    if ($LASTEXITCODE -ne 0) { throw "独立补测失败" }
} finally {
    if ($created) { Remove-Item -LiteralPath $probe }
}
```

完整回归在新 PowerShell 会话中指定一个空的 `XDG_CONFIG_HOME`，执行 `cargo test --locked --offline --workspace --no-fail-fast`。保留当前配置和空配置下的各自结果。

## 整改记录（2026-12-22）

按上节六项复现项与同批代码复核意见完成整改，保留原有行为断言，未删除或弱化验收用例。

### 复现项整改

- **A1 `puppet_public_direction`**：`src/research/puzzle.rs` 明确区分物理角与公开动作。`motion.radians` / `motion.degrees` / `motion.value` 保留内部右手值，新增 `motion.twist_degrees` / `motion.twist_steps` 和可由 `twist`/`hold` 直接执行的 `action`（axis、region、degrees 或 steps）；`assembly.actions`、`strict_moves` 与 `selections` 同步提供映射，口径与观察层 `Axes::resolve` 一致。`schema.md` 已说明区别。新增 `assembly_public_actions_execute_and_follow_frame` 核对正逆转、两条半转路径与随动轴。
- **A1 `puppet_snapshot_without_history`**：`assemble_state` 的傀儡一号离散贴纸与捆绑改为由当前装配姿态、分享码槽位映射及零件逻辑/碰撞体中心推导，隐藏贴纸归到实际承载零件；移除对 setup 历史与动作回放的依赖。无历史 `Table::from_boards` 与常规路径结果一致。
- **A6 `no_image_stop`**：`Player::solved` 改为读取真实棋局的 `Toolbox::is_solved`，`run` 与 `run_live` 在 `image:false` 的转动复原后都会立即结束，不执行同批后续动作。
- **A2 `final_write_failure`**：`note_board_change` 返回持久化结果并保留真实转动事实；转动回执写入 `export_error`，运行结果同步带出；失败后保持 dirty，下一次读取或转动会重试写入。新增 `Player::export_error`，原有错误读取用例仍保留。
- **A3 `next_in_feedback`**：`bounded_feedback` 对含 `content` 的回执按 UTF-8 字符边界分页，保留 `path`、`offset`、`size`、`truncated` 和按字节计算的 `next`，不再退回不可用的整段截断预览。新增 `feedback_pages_reconstruct_long_utf8_content` 用连续请求拼回含中文的原文件。
- **A1 `expanded_identity`**：`expanded.json` 同步写入 `format`、`puzzle`、`kind`、`definition_id`；`definition_id` 计算覆盖机械规则、判据与展开几何。初始化直接复用 `build_definition` 返回的展开数据，不再重复构建。

### 同批代码复核整改

- pCubes `Board::Pcubes` 保留原始构造定义，导出到 `definition.json` 的 `source_definition`；Wall、Bagua 也导出各自源定义。傀儡一号不导出分享码快照。
- `cubex-core` 新增 `Assembly::solved_rule()` 与 `saved_patterns()`。导出文件在 `assembly.solved` 中给出完整规则、`parameter`（如 `plane_count` 的数值）和 `saved_patterns` 的贴纸中心/法线/颜色，并保留 `solved_rule` 名称及参数/图案别名。
- 新增 `catalog_exports_include_source_and_full_solved_criteria`，覆盖带参数的 `plane_count` 目录样本与 `saved_patterns` 目录样本，核对原始源定义、参数、图案与引擎一致、展开身份一致。
- `src/desktop_tests.rs::scramble_and_switch` 固定测试比例 0.75，不再依赖本机用户偏好；未修改用户配置。

### 本地复核结果

在 Windows / Git Bash、Rust 1.100.0、mlua 0.11.6（Lua 5.4）下执行：

- `cargo fmt --all -- --check`：通过。
- 临时复制 `docs/agent-mlua/recheck.rs` 到 `tests/accept_research_review.rs` 后执行 `cargo test --locked --offline --test accept_research_review review_`：9 项独立补测全部通过，补测副本已清理。
- `cargo test --offline --test agent_research`：17 项通过（原 14 项加 3 项整改补测）。
- `cargo test --offline --workspace`：全仓测试通过（含桌面测试，默认本机配置下无失败）。
- `cargo run --offline -q --bin cubex-agent -- --help`：包含 `--research` 与说明。

本次整改未重新做桌面 GUI 人工复核，也未调用真实付费模型；这两项与真实模型自主求解能力仍留给独立复验。

## 第二轮独立复验

2026-12-22，Windows，Rust 1.100.0，基线 `907f41c` 加整改后的工作树。**暂缓签收，仅余 A1 导出动作与工具入参不兼容。** 继续保留第一轮桌面截图与取消实测记录。本轮复跑了 `run_live`，未重新操作 GUI 或调用付费模型。

| 检查 | 独立结果 |
|---|---|
| 原 [recheck.rs](recheck.rs) | 9 项全部通过。原先的六个失败用例已转绿。 |
| `cargo test --offline --locked --test agent_research` | 17 项全部通过，含长中文文本按游标拼回、判据和源定义。 |
| `cargo test --offline --locked --workspace --no-fail-fast` | 本机配置下 107 项通过、0 失败、1 忽略。另在比例 0.97 的隔离配置下复跑打乱测试也通过。 |
| 构建检查 | 格式、`git diff --check`、CLI 帮助均通过。 |
| [round2.rs](round2.rs) | 3 项中 2 项通过，1 项失败。 |

### 需要修复的 A1 用例

`verify_raw_action` 直接读取 `definition.json` 中的 `assembly.moves[name].action`，仅追加工具名。Puppet I 从 `u` 执行 `R`，大雁八卦从 `A0L1` 执行 `A2L2`。两例的 `hold` 和 `twist` 都拒绝了 `physical_degrees`，尚未进入物理判定。Puppet I 的公开角度已经正确为 +90°。

- [x] 在 `src/observation/axes.rs` 的 `public_actions` 中只导出工具协议接受的 `axis`、`region` 和 `degrees` 或 `steps`。物理数据保留在相邻的 `motion` 中。保持调用端严格字段校验。
- [x] 移除 `tests/agent_research.rs` 原第 704–706 行调用前删除三个 `physical_*` 字段的处理。原样调用的实际效果已核对，覆盖角度和步数两种动作。
- [x] 下列补测、原九项及全仓回归均通过后更新结论（见 [第二轮整改记录](#第二轮整改记录)）。

### 本轮新增的通过项

- `verify_puppet_pose_walk` 使用固定种子 241，连续走 128 步。每步之前对照几何和离散模型的全部 24 个有向动作，共 3072 次合法性比较。每步后逐一比对从真实姿态导出的 54 个贴纸槽位和捆绑组，全部一致。
- `verify_live_finish_without_image` 验证桌面运行循环在无图复原后只执行第一步。分别测试正常写盘和最终写盘失败，两次均保留复原事实，故障时事件和结果均带 `export_error`。

### 复跑第二轮用例

```powershell
$probe = Join-Path $PWD 'tests/accept_round2.rs'
$created = $false
try {
    [System.IO.File]::Copy((Join-Path $PWD 'docs/agent-mlua/round2.rs'), $probe, $false)
    $created = $true
    cargo test --locked --offline --test accept_round2 verify_
    if ($LASTEXITCODE -ne 0) { throw "第二轮独立补测失败" }
} finally {
    if ($created) { Remove-Item -LiteralPath $probe }
}
```

**非阻塞优化建议。** `src/agent/mod.rs` 的 `bounded_feedback` 从完整文本开始，每缩短一个字符就重新复制、序列化整页。建议先把候选片段上界限制到回执预算，再按 UTF-8 边界二分查找，减少读取大文件时的重复工作。

## 第二轮整改记录

2026-12-22，实现者按上节 A1 项整改并自测（Windows / Git Bash，Rust 1.100.0，mlua 0.11.6 / Lua 5.4，离线锁定依赖）：

- `src/observation/axes.rs::public_actions` 不再向 `action` 写入 `physical_radians`、`physical_degrees` 或 `physical_steps`，只保留工具协议接受的 `axis`、`region` 以及 `degrees` 或 `steps`。物理角与步骤仍保留在相邻的 `motion` / `strict_moves` 字段。
- `tests/agent_research.rs::assembly_public_actions_execute_and_follow_frame` 移除调用前删除 `physical_*` 字段的处理，改为直接原样分发导出的 `action`；新增字段集合断言（Puppet I 为 `axis/region/degrees`），并用直升机魔方的步数动作原样执行 `hold` 与 `twist`，覆盖角度与步数两种动作。
- 自测结果：`cargo fmt --all -- --check` 通过；临时复制 `docs/agent-mlua/round2.rs` 执行 `cargo test --locked --offline --test accept_round2 verify_` 为 3/3 通过（含 `verify_raw_action`）；临时复制 `docs/agent-mlua/recheck.rs` 执行 `review_` 为 9/9 通过；`cargo test --locked --offline --test agent_research` 为 17/17 通过；`cargo test --locked --offline --workspace --no-fail-fast` 为 107 通过、0 失败、1 忽略；`cargo run --locked --offline -q --bin cubex-agent -- --help` 仍显示 `--research`。
- 本次仅做实现者整改自测，未重新操作桌面 GUI、未调用真实付费模型，也未处理上节非阻塞优化建议；独立复验结论待验收者复核后更新。

## 最终签收

2026-12-22，Windows，Rust 1.100.0，基线 `907f41c` 加本次整改后的工作树。**A1–A8 通过，首版无剩余阻塞项。**

最终复验直接将 `assembly.moves[name].action` 传给 `hold` 与 `twist`，调用前没有删除或改写字段。傀儡一号在 `u` 后执行 `R`、大雁八卦在 `A0L1` 后执行 `A2L2` 均成功。直升机的 `steps` 动作也通过相同的原样调用检查。公开动作仅含 `axis`、`region` 和 `degrees` 或 `steps`，原有严格字段检查仍然生效。

| 独立复跑项目 | 结果 |
|---|---|
| [第一轮补测](recheck.rs) | 9/9 通过 |
| [第二轮补测](round2.rs) | 3/3 通过，包含原样动作、傀儡 128 步对照和无图复原停止 |
| `cargo test --locked --offline --test agent_research` | 17/17 通过 |
| `cargo test --locked --offline --workspace --no-fail-fast` | 107 通过，0 失败，1 忽略。总数含 17 项研究测试，另行运行的两轮补测不计入。忽略项为手动性能计时 `desktop_tests::large_scramble_timing`。 |
| 格式与入口 | `cargo fmt --all -- --check`、`git diff --check` 通过，CLI 帮助显示 `--research`。 |

桌面交互沿用[第一轮实测截图](gui-stop.png)及操作记录，最终复验重跑了离线运行循环，未再次操作 GUI。模型响应使用本地模拟数据，真实模型的自主研究能力不在签收范围内。长文本分页性能优化保留为后续建议。
