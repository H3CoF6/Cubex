# Cubex

Cubex 是一个用 Rust 2024 开发的异型魔方模拟器项目。目标是让人和 AI 在同一套规则下尝试复原，让观众看到一次试转如何变成猜想、实验、短公式和可复现的教程。

在项目根目录运行 `cargo run` 启动经典三阶。魔方由六次平面切割生成。运行 `cargo test --workspace` 检查几何、转动、回放、拾取和图片导出。

- 拖动色块转层，短距离试转后松手会回弹。拖动空白处或按住右键拖动可改变视角，滚轮缩放。
- 按 R、L、U、D、F、B 转动外层，M、E、S 转动中层。按住 Shift 反向转动。记号跟随魔方的坐标轴，右上角的方向标随视角更新。
- 打乱会从复原态开始做 20 步随机转动。用 Ctrl+Z 撤销，Ctrl+Shift+Z 重做。macOS 使用 Command。复原会清空记录。
- 转动结束后点击「导出 PNG」，当前局面会以当前朝向自动居中，保存到工作目录，文件名为 `cubex-时间戳.png`。图片为 1600 × 1600 透明背景。

界面内嵌基于思源黑体的中文字体子集 CubexCN，使用 [SIL OFL 1.1](assets/OFL.txt) 许可。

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

原生三维谜题通过 `cubex_core::assembly::Assembly` 定义。每个刚体分别提供选层体积、碰撞凸多面体和显示表面。调用 `preview` 可取得参与转动的零件，或跨层原因、首次发生阻挡的接触角（弧度）。复原判定要求每个刚体回到初始位置和朝向。参见 [偏心轴与凸起碰撞示例](crates/cubex-core/tests/assembly.rs)。

傀儡 1 号还支持用 `--geometry` 独立试转。程序从形状、贴纸和捆绑信息构建 20 个刚体，按三维运动路径检查阻挡。大写转单层，小写转两层。这里的半转必须指定方向，`R2` 沿 `R` 转，`R2'` 沿 `R'` 转。

```sh
cargo run -q -p cubex-twistylab --example play -- --geometry --solved R u "R'" "R2'" R2 < crates/cubex-twistylab/tests/puppet.code
```

第一步 `R` 会跨过连体块。完成 `u` 后，`R'` 和 `R2'` 起转就会碰到另一块，`R2` 能转过去。输出的接触角使用度数。模型保留外层方格的完整尺寸，收窄了内层碰撞体以预留转动空间。分享码没有实物倒角和装配间隙，接触角只适用于这个模型。

## pCubes 连体魔方

使用 `--geometry` 把支持的 `Cubic_Bandaged` 模型写入目录条目的 `definition` 字段。下列命令依次生成目录、批量检查试转和逆转、在 B1 上试转。

```sh
python3 -B tools/import_pcubes.py ../pCubes/Puzzles --geometry > catalog.json
cargo run -q -p cubex-format --example catalog -- catalog.json
cargo run -q -p cubex-format --example catalog -- catalog.json Cubic/Bandaged/Bandaged-2/B1.xml R U "U'"
```

B1 的右层被连体块卡住，随后上层可以转动并转回。高阶模型可用 `2R` 选右起第二层，`Rw` 选右侧两层，`3Rw` 选右侧三层，`2-3R` 同时选右起第二、三层。选层跨过连体块时需要显式选择更宽的范围。

导入器静态解析标准三轴模板中的 `ParseTxt` 长方体和外壳自动补齐规则。额外切割、隐藏或其他自定义操作会在这类条目中留下 `geometry_skip`。原版操作宏不参与试转。坐标以小块边长为单位，从 pCubes 的 (x, y, z) 转为 (x, z, -y)。

独立的 `definition` JSON 也可以交给 `cubex_format::load`。版本 1 的 `parts` 为刚体列表，每个刚体用 `surface` 指定一组长方体，可分别提供 `logical` 和 `collision` 覆盖默认选层体积和碰撞体。每个长方体用 `min`、`max` 表示两个对角，`stickers` 按 +X、−X、+Y、−Y、+Z、−Z 排列，裸面填 null。`turns` 中每项指定轴 `axis`、轴上一点 `pivot`（默认原点）、沿单位轴的选层区间 `min` 到 `max` 和记号到右手有向角度的映射 `degrees`。
